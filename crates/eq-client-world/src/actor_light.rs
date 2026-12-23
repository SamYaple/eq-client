//! Characters lit as the engine lights them: by the zone's ambient and sun,
//! as far as the ground around each lets them through, and by the three lights
//! strongest where it stands, the zone's lamps and those people carry alike
//! (`docs/zone-lighting.md`).
//!
//! Many characters share a mesh and a material, so neither can hold one
//! character's light. Each drawn part carries it as its [`MeshTag`] instead:
//! which row of one small picture, [`LIGHTS`], holds its light. A character's
//! material has that picture as its emissive texture, which an unlit material
//! never shows, and Bevy's shader is edited to add the light up. A part without a
//! tag is drawn as its texture is, and the zone's own surfaces by the light in
//! their vertices ([`takes_vertex_light`]).
use crate::{
    character::AnimatedCharacter,
    entities::NearbyEntities,
    lighting::{self, SceneLights},
    rich_light::Tuning,
    scene::Player,
    shader_edits::Edit,
    zone_light::{BaseInputs, PassLight},
};
use bevy::{
    asset::{RenderAssetUsages, uuid_handle},
    image::ImageSampler,
    mesh::MeshTag,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

/// The picture that holds the light of each character: 32-bit floats, a byte to
/// each channel. A row is nine vectors: the ambient, the sun, the way toward it,
/// then where each of three lights is and its colour.
pub const LIGHTS: Handle<Image> = uuid_handle!("0f3a4b52-6c1d-4e0e-9a57-3f1c62b7d845");

/// A row of the picture.
type Row = [[f32; 4]; 9];
/// Floats in a row.
const ROW: usize = 36;
/// Rows in the picture, two for each character: its body, then what it holds.
const ROWS: usize = 1024;

pub(crate) const EDITS: [Edit; 2] = [
    Edit {
        shader: "bevy_pbr/render/pbr.wesl",
        theirs: "        out.color = pbr_input.material.base_color;
    }",
        ours: "        out.color = actor_lit(in, pbr_input.material);
    }",
    },
    Edit {
        shader: "bevy_pbr/render/pbr.wesl",
        theirs: "@fragment
fn fragment(",
        ours: "@if(!PREPASS_PIPELINE && !MESHLET_MESH_MATERIAL_PASS) {
// Two vectors of the picture of lights (actor_light.rs), a byte to each channel.
fn actor_floats(in: VertexOutput, row: u32, vector: u32) -> vec4<f32> {
    var floats: vec4<f32>;
    for (var i = 0u; i < 4u; i += 1u) {
        let at = vec2<u32>(vector * 4u + i, row);
@if(BINDLESS) {
        let slot = package::render::mesh_bindings::mesh[in.instance_index]
            .material_and_lightmap_bind_group_slot & 0xffffu;
        let texel = textureLoad(bevy_render::bindless::bindless_textures_2d[
            package::render::pbr_bindings::material_indices[slot].emissive_texture], at, 0);
} @else {
        let texel = textureLoad(package::render::pbr_bindings::emissive_texture, at, 0);
}
        floats[i] = bitcast<f32>(pack4x8unorm(texel));
    }
    return floats;
}

// A character's light: the ambient, the sun and up to three lights, which
// together multiply the texture in the display's own values. The tag is one
// more than the row that holds them.
fn actor_lit(in: VertexOutput, material: pbr_types::StandardMaterial) -> vec4<f32> {
    let tag = package::render::mesh_bindings::mesh[in.instance_index].tag;
    if tag == 0u || (material.flags & pbr_types::STANDARD_MATERIAL_FLAGS_EMISSIVE_TEXTURE_BIT) == 0u {
        return zone_lit(in, material.base_color);
    }
    let row = tag - 1u;
    let normal = normalize(in.world_normal);
    let ambient = actor_floats(in, row, 0u);
    var light = ambient.rgb;
    light += actor_floats(in, row, 1u).rgb * max(dot(normal, actor_floats(in, row, 2u).xyz), 0.0);
    for (var slot = 0u; slot < 3u; slot += 1u) {
        let lamp = actor_floats(in, row, 3u + slot * 2u);
        if lamp.w > 0.0 {
            let way = lamp.xyz - in.world_position.xyz;
            let squared = max(dot(way, way), 0.0001);
            light += actor_floats(in, row, 4u + slot * 2u).rgb * min(lamp.w / squared, 2.0)
                * max(dot(normal, way) / sqrt(squared), 0.0);
        }
    }
    if ambient.w > 0.0 {
        light.b = max(8.0 * (light.b - light.r), light.b);
    }
    return vec4<f32>(
        display_linear(display_value(material.base_color.rgb) * saturate(light)),
        material.base_color.a);
}

fn display_value(linear: vec3<f32>) -> vec3<f32> {
    return select(1.055 * pow(linear, vec3(1.0 / 2.4)) - 0.055, linear * 12.92,
        linear <= vec3(0.0031308));
}

fn display_linear(seen: vec3<f32>) -> vec3<f32> {
    return select(pow((seen + 0.055) / 1.055, vec3(2.4)), seen / 12.92,
        seen <= vec3(0.04045));
}

// A zone surface: its vertices hold light in the display's own values, which
// the engine multiplies the texture by. Bevy has multiplied the linear texture
// by them.
fn zone_lit(in: VertexOutput, color: vec4<f32>) -> vec4<f32> {
@if(VERTEX_COLORS) {
@if(BINDLESS) {
    let slot = package::render::mesh_bindings::mesh[in.instance_index]
        .material_and_lightmap_bind_group_slot & 0xffffu;
    let marked = package::render::pbr_bindings::material_array[
        package::render::pbr_bindings::material_indices[slot].material].emissive.a;
} @else {
    let marked = package::render::pbr_bindings::material.emissive.a;
}
    if marked > 0.5 {
        let light = in.color.rgb;
        let surface = saturate(color.rgb / max(light, vec3(0.000001)));
        return vec4<f32>(display_linear(display_value(surface) * light), color.a);
    }
}
    return color;
}
}

@fragment
fn fragment(",
    },
];

/// Has a material draw the light of the character that wears it.
pub fn takes_light(material: &mut StandardMaterial) {
    material.emissive_texture = Some(LIGHTS);
}

/// Has an unlit material take its vertices' colour as the display's own values
/// and multiply its texture by it there, as the engine does, where Bevy
/// multiplies linear ones.
/// The mark is the weight of an emissive colour, which such a material has none
/// of.
pub const fn takes_vertex_light(material: &mut StandardMaterial) {
    material.emissive_exposure_weight = 1.0;
}

/// Has every one of a model's materials draw its character's light.
///
/// # Panics
///
/// When a material isn't in the store.
pub fn take_light<'a>(
    primitives: impl IntoIterator<Item = &'a (Handle<Mesh>, Handle<StandardMaterial>)>,
    materials: &mut impl crate::staged::Store<StandardMaterial>,
) {
    for (_, material) in primitives {
        takes_light(&mut materials.get_mut(material.id()).expect("its own material"));
    }
}

/// Registers the lights' picture. The renderer's order runs [`update`], which
/// keeps it.
///
/// # Panics
///
/// When the app keeps no images yet.
pub fn register(app: &mut App) {
    app.world_mut()
        .resource_mut::<Assets<Image>>()
        .insert(LIGHTS.id(), picture(&[]))
        .expect("a fixed id is always free");
}

fn picture(rows: &[Row]) -> Image {
    let size = |size: usize| u32::try_from(size).expect("a small picture");
    let mut bytes: Vec<u8> = rows
        .as_flattened()
        .as_flattened()
        .iter()
        .flat_map(|float| float.to_le_bytes())
        .collect();
    bytes.resize(ROW * ROWS * 4, 0);
    let mut image = Image::new(
        Extent3d {
            width: size(ROW),
            height: size(ROWS),
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        bytes,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::nearest();
    image
}

/// What a character's light is worked out from besides the zone's.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Taker {
    /// Its body, where the ground is this bright ([`SceneLights::brightness_at`]).
    /// The brightness scales the zone's ambient and sun, neither the floor
    /// nor the lights (`EQGraphicsDX9.dll` 0x100756e0, the `SkinMeshOld` effect).
    Body(f32),
    /// What it holds: drawn as a placed model, which the brightness by the
    /// character doesn't dim (inferred; a picture of the original shows it).
    Held,
}

/// The row of the picture for a character standing at `at`, with the three
/// lights strongest there by radius over squared distance, however far they
/// are (0x1000bb70).
fn row(taker: Taker, inputs: BaseInputs, at: Vec3, lights: &[PassLight]) -> Row {
    let mut row = Row::default();
    let (sun, toward) = inputs
        .sun
        .map_or(([0.0; 3], [0.0; 3]), |sun| (sun.rgb, sun.toward));
    let ambient = |share: f32| -> [f32; 3] {
        std::array::from_fn(|channel| {
            (inputs.ambient[channel] * share + inputs.special[channel]).min(1.0)
        })
    };
    let (ambient, sun, lift) = match taker {
        Taker::Body(bright) => {
            let ambient = ambient(bright);
            (
                ambient.map(|channel| ((channel - 0.1) * 1.111).max(0.0)),
                sun.map(|channel| (channel * bright - 0.005).max(0.0)),
                // What makes characters stand out in blue to ultravision.
                ambient[2] > 0.3 && ambient[2] > ambient[0],
            )
        }
        Taker::Held => (ambient(1.0), sun, false),
    };
    let vector = |[x, y, z]: [f32; 3], w: f32| [x, y, z, w];
    row[0] = vector(ambient, f32::from(u8::from(lift)));
    row[1] = vector(sun, 0.0);
    row[2] = vector(toward, 0.0);
    for (slot, light) in lighting::ranked(at.to_array(), lights).enumerate() {
        let light = &lights[light];
        row[3 + slot * 2] = vector(light.position, light.strength());
        row[4 + slot * 2] = vector(light.rgb, 0.0);
    }
    row
}

/// What a character takes from where it stands: the room's glow (red, green and
/// blue, [`SceneLights::glow_at`]; none without Rich Lighting) and, last, how
/// bright the ground around it is. Measured at most once a second, and eased
/// toward over a quarter of one, as the original does its brightness (0x100371f0).
#[derive(Clone, Copy, Debug)]
struct Surroundings {
    shown: Vec4,
    measured: Vec4,
    at: Vec3,
    when: Instant,
    eased: Instant,
}

impl Surroundings {
    fn measure(scene: &SceneLights, tuning: Option<&Tuning>, at: Vec3) -> Vec4 {
        let glow = tuning.map_or([0.0; 3], |tuning| scene.glow_at(at, tuning));
        Vec3::from(glow).extend(scene.brightness_at(at))
    }

    fn new(scene: &SceneLights, tuning: Option<&Tuning>, at: Vec3, now: Instant) -> Self {
        let measured = Self::measure(scene, tuning, at);
        Self {
            shown: measured,
            measured,
            at,
            when: now,
            eased: now,
        }
    }

    fn follow(
        &mut self,
        scene: &SceneLights,
        tuning: Option<&Tuning>,
        at: Vec3,
        now: Instant,
    ) -> Vec4 {
        // The zone stands still, so only a character that moved can stand
        // on other ground.
        if at != self.at && now.duration_since(self.when) >= Duration::from_secs(1) {
            (self.measured, self.at, self.when) = (Self::measure(scene, tuning, at), at, now);
        }
        let step = now.duration_since(self.eased).as_secs_f32() * 4.0;
        self.eased = now;
        self.shown += (self.measured - self.shown).clamp(Vec4::splat(-step), Vec4::splat(step));
        self.shown
    }
}

/// The characters lit so far: which pair of rows each has, and what it keeps
/// from frame to frame.
#[derive(Default)]
pub struct Lit {
    characters: HashMap<Entity, (usize, Surroundings)>,
    /// Whether they were last lit with Rich Lighting.
    rich: bool,
    rows: Vec<Row>,
}

impl Lit {
    /// The pair of rows a character has or now takes; None when the picture is
    /// full, which leaves it its whole texture.
    fn pair(&mut self, root: Entity, new: impl FnOnce() -> Surroundings) -> Option<usize> {
        if let Some((pair, _)) = self.characters.get(&root) {
            return Some(*pair);
        }
        let taken: HashSet<_> = self.characters.values().map(|(pair, _)| *pair).collect();
        let pair = (0..ROWS / 2).find(|pair| !taken.contains(pair))?;
        self.characters.insert(root, (pair, new()));
        Some(pair)
    }
}

/// Whose light is worked out: the characters in the zone, not the figures the
/// windows and character select draw.
type Characters<'w, 's> = (
    Query<'w, 's, Entity, With<Player>>,
    Query<'w, 's, (&'static AnimatedCharacter, &'static Transform)>,
);

/// Lights the characters of a zone the zone light colours by vertex, and draws
/// those of any other by their textures alone.
pub fn update(
    (mut commands, real): (Commands, eq_client_state::real_clock::RealClock),
    (scene, tuning): (Option<Res<SceneLights>>, Option<Res<Tuning>>),
    nearby: Res<NearbyEntities>,
    (own, characters): Characters,
    children: Query<&Children>,
    mut drawn: Query<Option<&mut MeshTag>, With<Mesh3d>>,
    (mut images, mut lit): (ResMut<Assets<Image>>, Local<Lit>),
) {
    let scene = scene.as_deref();
    let light = scene.and_then(|scene| Some((scene, scene.actors()?)));
    let rich = light.as_ref().is_some_and(|(_, actors)| actors.rich);
    let tuning = tuning.map_or_else(Tuning::default, |tuning| *tuning);
    let tuning = rich.then_some(&tuning);
    let roots = || own.iter().chain(nearby.rendered.values().copied());
    if light.is_some() && lit.rich == rich {
        let present: HashSet<_> = roots().collect();
        lit.characters.retain(|root, _| present.contains(root));
    } else {
        lit.characters.clear();
        lit.rich = rich;
    }
    let now = real.now();
    let mut rows = lit.rows.clone();
    for root in roots() {
        let Ok((character, transform)) = characters.get(root) else {
            continue;
        };
        let at = transform.translation;
        let tags = light.as_ref().and_then(|(scene, actors)| {
            let pair = lit.pair(root, || Surroundings::new(scene, tuning, at, now))?;
            let (_, around) = lit.characters.get_mut(&root)?;
            let around = around.follow(scene, tuning, at, now);
            let row = |taker| {
                let mut row = row(taker, actors.inputs, at, &actors.lights);
                if actors.rich {
                    // The colour of a room's glow would set off the lift, which
                    // is there to tell characters from the dark.
                    let ambient = Vec4::from(row[0]).truncate() + around.truncate();
                    row[0] = ambient.extend(0.0).to_array();
                }
                row
            };
            if rows.len() < pair * 2 + 2 {
                rows.resize(pair * 2 + 2, Row::default());
            }
            rows[pair * 2] = row(Taker::Body(around.w));
            rows[pair * 2 + 1] = row(Taker::Held);
            u32::try_from(pair * 2 + 1).ok()
        });
        let (body, item) = tags.map_or((0, 0), |tag| (tag, tag + 1));
        let held = character
            .held
            .iter()
            .flatten()
            .filter_map(|held| children.get(held.entity).ok())
            .flatten()
            .map(|part| (*part, item));
        let parts = character.parts.iter().map(|part| (part.entity, body));
        for (part, tag) in parts.chain(held) {
            match drawn.get_mut(part) {
                Ok(Some(mut kept)) if kept.value != tag => kept.value = tag,
                Ok(None) if tag != 0 => {
                    commands.entity(part).insert(MeshTag::new(tag));
                }
                _ => {}
            }
        }
    }
    if lit.rows != rows {
        if let Some(mut image) = images.get_mut(LIGHTS.id()) {
            *image = picture(&rows);
        }
        lit.rows = rows;
    }
}

#[cfg(test)]
mod tests;
