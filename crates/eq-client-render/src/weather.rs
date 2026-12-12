//! Procedural precipitation for the gameplay camera. Zone authority lives in
//! [`ClientWorld`]. This module only chooses how to draw it.
use super::{OrbitCamera, SceneInfo, online::OnlineState, options::OptionsState};
use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::NoFrustumCulling,
    light::NotShadowCaster,
    mesh::{Indices, PrimitiveTopology},
    picking::Pickable,
    prelude::*,
};
use eq_client_assets::{ZoneAsset, ZonePrimitive};
mod installed;
use eq_client_core::{clock::Weather, movement::CollisionWorld, qol::Fix, world::ClientWorld};

const VOLUME: Vec3 = Vec3::new(96.0, 76.0, 96.0);
const LOOK_AHEAD: f32 = 20.0;
/// Where each drop's fall starts, above the eye: the top of the drop box at
/// its highest look-ahead, so the answer never changes with camera pitch.
const FALL_START: f32 = VOLUME.y * 0.5 + LOOK_AHEAD;
/// How far above the start of its fall a drop's line test begins. The
/// original tests a line from 500 above a drop's spawn point to 500 below it
/// and stops the drop on the first surface from the top (`EQGraphicsDX9.dll`
/// 0x1006db60; read 2026-11-30).
const COVER_REACH: f32 = 500.0;
const FADE_SECONDS: f32 = 0.5;

/// [I] Absent-install presentation tuning in world units. Density uses `EQEmu`'s ordinary 1–10
/// intensity range; the speed, size, color and budget are inferred.
struct Style {
    limit: u16,
    velocity: Vec3,
    half_size: Vec2,
    color: [f32; 4],
    seed: u32,
}

const RAIN: Style = Style {
    limit: 480,
    velocity: Vec3::new(13.0, -110.0, 4.0),
    half_size: Vec2::new(0.04, 0.9),
    color: [0.53, 0.66, 0.80, 0.57],
    seed: 1,
};
const SNOW: Style = Style {
    limit: 320,
    velocity: Vec3::new(4.0, -12.0, 2.0),
    half_size: Vec2::new(0.13, 0.11),
    color: [0.90, 0.93, 1.0, 0.78],
    seed: 2,
};

/// Only draw weather in the scene for this admission. A sky of zero is the
/// header's explicit no-sky marker. A missing sky defers drawing.
fn visible_weather(
    world: &ClientWorld,
    scene: &SceneInfo,
    clearly: bool,
) -> Option<(u64, [f32; 2])> {
    if clearly
        || !world.connected()
        || scene.zone_name.is_empty()
        || !scene.zone_name.eq_ignore_ascii_case(world.zone())
        || world.sky().is_none_or(|sky| sky.sky == 0)
    {
        return None;
    }
    #[allow(clippy::cast_precision_loss, reason = "intensity is capped at 10")]
    let strength = |value: u32| value.min(10) as f32 / 10.0;
    let density = match world.weather()? {
        Weather::Rain { intensity } => [strength(intensity), 0.0],
        Weather::Snow { intensity } => [0.0, strength(intensity)],
        Weather::Clear => [0.0, 0.0],
        Weather::Unknown { .. } => return None,
    };
    Some((world.session_id()?, density))
}

#[derive(Default)]
struct Layer {
    density: f32,
    travel: Vec3,
}

impl Layer {
    fn step(&mut self, target: f32, velocity: Vec3, dt: f32) {
        let change = dt / FADE_SECONDS;
        let difference = target - self.density;
        self.density = if difference.abs() <= change {
            target
        } else {
            self.density + difference.signum() * change
        };
        if self.density > 0.0 {
            self.travel = (self.travel + velocity * dt).rem_euclid(VOLUME);
        }
    }
}

/// The two independently fading layers within the same bounded mesh.
#[derive(Resource)]
pub(super) struct Field {
    epoch: u64,
    admission: Option<u64>,
    rain: Layer,
    snow: Layer,
}

impl Default for Field {
    fn default() -> Self {
        // A reset remains observable even if zoning is rejected and the same
        // admission receives new weather in this receive batch.
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        Self {
            epoch: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            admission: None,
            rain: Layer::default(),
            snow: Layer::default(),
        }
    }
}

impl Field {
    fn step(&mut self, admission: u64, [rain, snow]: [f32; 2], dt: f32) {
        if self.admission != Some(admission) {
            *self = Self {
                admission: Some(admission),
                ..default()
            };
        }
        self.rain.step(rain, RAIN.velocity, dt);
        self.snow.step(snow, SNOW.velocity, dt);
    }

    /// The drops around `camera`. With `world`, a drop under a surface
    /// within [`COVER_REACH`] above the top of its fall is left out:
    /// precipitation stops on roofs, so none falls inside a building.
    fn geometry(&self, camera: &Transform, world: Option<&CollisionWorld>) -> (Vec3, Quads) {
        let forward = camera.rotation * Vec3::NEG_Z;
        let right = camera.rotation * Vec3::X;
        let up = camera.rotation * Vec3::Y;
        let lead = forward * LOOK_AHEAD;
        let anchor = camera.translation + lead;
        let rain_count = self.rain.density * f32::from(RAIN.limit);
        let snow_count = self.snow.density * f32::from(SNOW.limit);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        // Both counts are bounded by their layer's limit.
        let capacity = (rain_count.ceil() + snow_count.ceil()) as usize;
        let shelter = Shelter {
            world,
            top: camera.translation.y + FALL_START + COVER_REACH,
        };
        let mut quads = Quads {
            positions: Vec::with_capacity(capacity * 4),
            colors: Vec::with_capacity(capacity * 4),
            indices: Vec::with_capacity(capacity * 6),
            uvs: Vec::with_capacity(capacity * 4),
        };
        let rain_axis = -RAIN.velocity.normalize();
        let rain_side = forward.cross(rain_axis).normalize_or(right);
        quads.add_layer(
            &RAIN,
            (rain_count, self.rain.travel),
            (anchor, lead),
            (rain_side, rain_axis),
            &shelter,
        );
        // Tilt the short flakes in their billboard plane.
        let diagonal = std::f32::consts::FRAC_1_SQRT_2;
        quads.add_layer(
            &SNOW,
            (snow_count, self.snow.travel),
            (anchor, lead),
            ((right + up) * diagonal, (up - right) * diagonal),
            &shelter,
        );
        (anchor, quads)
    }
}

/// What a drop's fall meets: the zone's drawn faces and its placed objects',
/// whichever way they face and solid or not. The original's line test reads
/// the zone mesh and every actor not built on a skeleton, keeps faces it
/// treats as passable and skips those it treats as invisible, and has no
/// facing test (`EQGraphicsDX9.dll` 0x1006dc8f..0x1006dc9f, 0x1018c510,
/// 0x1006db40). So rain stops on awnings and tree tops, unlike a walker.
/// Doors are left out (a labelled departure: they move, and few roof
/// anything), and every placed object counts, skeletal or not.
#[derive(Default, Resource)]
pub(super) struct Cover(Option<CollisionWorld>);

impl Cover {
    /// Built with the zone's collision, off the render thread.
    pub(super) fn of(zone: &ZoneAsset) -> Self {
        let mut triangles = drawn_triangles(&zone.primitives, Mat4::IDENTITY);
        for object in &zone.objects {
            if let Some(model) = zone.models.get(object.model) {
                let transform = super::scene_collision::object_transform(object).to_matrix();
                triangles.extend(drawn_triangles(&model.primitives, transform));
            }
        }
        Self(CollisionWorld::new(triangles).ok())
    }
}

fn drawn_triangles(primitives: &[ZonePrimitive], transform: Mat4) -> Vec<[[f32; 3]; 3]> {
    primitives
        .iter()
        .flat_map(|primitive| {
            primitive
                .indices
                .as_chunks::<3>()
                .0
                .iter()
                .filter_map(|indices| {
                    let corner = |index: u32| {
                        let point = Vec3::from_array(*primitive.positions.get(index as usize)?);
                        Some(transform.transform_point3(point).to_array())
                    };
                    Some([
                        corner(indices[0])?,
                        corner(indices[1])?,
                        corner(indices[2])?,
                    ])
                })
        })
        .collect()
}

/// What stops a falling drop before it reaches its place.
struct Shelter<'a> {
    world: Option<&'a CollisionWorld>,
    /// The height every drop's line test starts from.
    top: f32,
}

impl Shelter<'_> {
    /// Whether a surface lies between the top of the line test and `drop`,
    /// in the renderer's frame.
    fn covers(&self, drop: Vec3) -> bool {
        let Some(world) = self.world else {
            return false;
        };
        let fall = self.top - drop.y;
        fall > 0.0
            && world
                .ray_distance(Vec3::new(drop.x, self.top, drop.z), Vec3::NEG_Y, fall)
                .is_some()
    }
}

#[derive(Default)]
struct Quads {
    positions: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
    uvs: Vec<[f32; 2]>,
}

impl Quads {
    /// Sample a repeatable field in world space and wrap it around the eye.
    /// Edge fades hide each wrap. Only the visible density's slots are built.
    fn add_layer(
        &mut self,
        style: &Style,
        (count, travel): (f32, Vec3),
        (anchor, lead): (Vec3, Vec3),
        (right, up): (Vec3, Vec3),
        shelter: &Shelter,
    ) {
        let mut seed = style.seed;
        let offset = travel - anchor.rem_euclid(VOLUME);
        let half = VOLUME * 0.5;
        for slot in 0..style.limit {
            let weight = (count - f32::from(slot)).min(1.0);
            if weight <= 0.0 {
                break;
            }
            let initial = Vec3::new(sample(&mut seed), sample(&mut seed), sample(&mut seed));
            let center = (initial * VOLUME + offset + half).rem_euclid(VOLUME) - half;
            let scale = 0.7 + 0.6 * sample(&mut seed);
            let edge = ((half - center.abs()).min_element() / 8.0).clamp(0.0, 1.0);
            let near = (((center + lead).length() - 4.0) / 8.0).clamp(0.0, 1.0);
            if shelter.covers(anchor + center) {
                continue;
            }
            let [red, green, blue, alpha] = style.color;
            self.push(
                center,
                right * style.half_size.x * scale,
                up * style.half_size.y * scale,
                [red, green, blue, alpha * weight * edge * near],
            );
        }
    }

    fn push(&mut self, center: Vec3, right: Vec3, up: Vec3, color: [f32; 4]) {
        self.push_uv(center, right, up, color, [0.0, 0.0, 1.0, 1.0]);
    }
    fn push_uv(
        &mut self,
        center: Vec3,
        right: Vec3,
        up: Vec3,
        color: [f32; 4],
        [left, top, right_uv, bottom]: [f32; 4],
    ) {
        self.uvs.extend([
            [left, bottom],
            [right_uv, bottom],
            [right_uv, top],
            [left, top],
        ]);
        let first = u32::try_from(self.positions.len()).expect("bounded weather mesh");
        self.positions.extend(
            [-right - up, right - up, right + up, -right + up]
                .map(|corner| (center + corner).to_array()),
        );
        self.colors.extend([color; 4]);
        self.indices
            .extend([0, 1, 2, 0, 2, 3].map(|index| first + index));
    }

    fn write(self, mesh: &mut Mesh) {
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, self.colors);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs);
        mesh.insert_indices(Indices::U32(self.indices));
    }
}

/// A deterministic sample in [0, 1), with no global random resource.
fn sample(seed: &mut u32) -> f32 {
    *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    f32::from_bits(0x3f80_0000 | (*seed >> 9)) - 1.0
}

pub(super) struct Drawn {
    entity: Entity,
    mesh: Handle<Mesh>,
}

/// Draw in a single depth-tested mesh, using the scene camera's grading and
/// distance fog. Release the mesh when there is no visible precipitation.
#[allow(clippy::needless_pass_by_value, clippy::too_many_arguments)]
fn update(
    mut commands: Commands,
    time: Res<Time>,
    online: Res<OnlineState>,
    scene: Res<SceneInfo>,
    options: Res<OptionsState>,
    cover: Res<Cover>,
    settings: Res<crate::ViewerSettings>,
    mut installed: Local<installed::Runtime>,
    cameras: Query<(&Camera, &Transform), With<OrbitCamera>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    (mut field, mut drawn): (ResMut<Field>, Local<Option<Drawn>>),
) {
    let weather = visible_weather(
        online.world(),
        &scene,
        options.options.qol.on(Fix::ClearView),
    );
    let camera = cameras.single().ok().filter(|(camera, transform)| {
        camera.is_active && transform.translation.is_finite() && transform.rotation.is_finite()
    });
    if let (Some((admission, density)), Some((_, camera))) = (weather, camera) {
        if installed.update(
            (admission, field.epoch),
            density,
            time.delta_secs(),
            camera,
            cover.0.as_ref(),
            &settings,
            &scene,
            &mut commands,
            &mut meshes,
            &mut materials,
            &mut images,
        ) {
            field.rain = Layer::default();
            field.snow = Layer::default();
            if let Some(old) = drawn.take() {
                commands.entity(old.entity).despawn();
            }
            return;
        }
        field.step(admission, density, time.delta_secs());
        if field.rain.density > 0.0 || field.snow.density > 0.0 {
            let (anchor, quads) = field.geometry(camera, cover.0.as_ref());
            let transform = Transform::from_translation(anchor);
            if let Some(existing) = &*drawn {
                if let Some(mut mesh) = meshes.get_mut(&existing.mesh) {
                    quads.write(&mut mesh);
                }
                commands.entity(existing.entity).insert(transform);
            } else {
                let mut mesh = Mesh::new(
                    PrimitiveTopology::TriangleList,
                    RenderAssetUsages::default(),
                );
                quads.write(&mut mesh);
                let mesh = meshes.add(mesh);
                let material = materials.add(StandardMaterial {
                    alpha_mode: AlphaMode::Blend,
                    cull_mode: None,
                    unlit: true,
                    ..default()
                });
                let entity = commands
                    .spawn((
                        Mesh3d(mesh.clone()),
                        MeshMaterial3d(material),
                        transform,
                        NoFrustumCulling,
                        NotShadowCaster,
                        Pickable::IGNORE,
                    ))
                    .id();
                *drawn = Some(Drawn { entity, mesh });
            }
            return;
        }
    } else {
        *field = Field::default();
        installed.clear(&mut commands);
    }
    if let Some(old) = drawn.take() {
        commands.entity(old.entity).despawn();
    }
}

/// Registers the precipitation's update, after the orbit camera has moved and
/// before the player is shown.
pub(crate) struct WeatherPlugin;

impl Plugin for WeatherPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            update
                .after(crate::orbit_camera)
                .before(crate::camera::show_player)
                .in_set(crate::Stage::Present),
        );
    }
}

#[cfg(test)]
mod tests;
