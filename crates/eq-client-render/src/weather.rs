//! Installed or explicitly local precipitation for the gameplay camera. Zone authority lives in
//! [`ClientWorld`]. This module only chooses how to draw it.
use super::{OrbitCamera, SceneInfo, online::OnlineState, options::OptionsState};
use bevy::{mesh::Indices, prelude::*};
use eq_client_assets::{ZoneAsset, ZonePrimitive, precipitation::KINDS};
mod installed;
use eq_client_core::{clock::Weather, movement::CollisionWorld, qol::Fix, world::ClientWorld};

mod emission;
// [I] Native runtime color supplier endpoints remain unresolved. The types
// after rain and snow take their texture's own colours.
const PLAIN: [f32; 4] = [1.0, 1.0, 1.0, 0.78];
const COLORS: [[f32; 4]; KINDS.len()] = [
    [0.53, 0.66, 0.80, 0.57],
    [0.90, 0.93, 1.0, 0.78],
    PLAIN,
    PLAIN,
    PLAIN,
    PLAIN,
    PLAIN,
];

/// Why no weather is drawn, for the log: each names the one test that held
/// it back, in the order they are made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Withheld {
    ClearView,
    Disconnected,
    SceneNotThisZone,
    NoWeatherReport,
    UnreadKind,
    NoSession,
}

/// The last decision the log told: the kind and report asked for, or why not.
type Decision = Result<(Option<u8>, u64), Withheld>;

/// Only draw weather in the scene for this admission. The zone's sky value
/// takes no part: the program applies a weather report before it looks at the
/// sky, and nothing on that path tests the zone (`eqgame.exe` 0x445709,
/// 0x4c38d5-0x4c38e9).
fn visible_weather(
    world: &ClientWorld,
    scene: &SceneInfo,
    clearly: bool,
) -> Result<(u64, emission::Request), Withheld> {
    if clearly {
        return Err(Withheld::ClearView);
    }
    if !world.connected() {
        return Err(Withheld::Disconnected);
    }
    if scene.zone_name.is_empty() || !scene.zone_name.eq_ignore_ascii_case(world.zone()) {
        return Err(Withheld::SceneNotThisZone);
    }
    let (kind, target) = match world.weather().ok_or(Withheld::NoWeatherReport)? {
        Weather::Rain { intensity } => (Some(0), strength(intensity)),
        Weather::Snow { intensity } => (Some(1), strength(intensity)),
        // [I] The SDK's Clear discards raw kind. Retain the current type
        // while emission ramps to zero; do not manufacture a packet kind.
        Weather::Clear => (None, 0.0),
        Weather::Unknown {
            kind: 255,
            intensity,
        } => (Some(255), strength(intensity)),
        // The report's kind picks the configured type as it stands: 2 is
        // hail, then ice, blood, slime and fire (eqgame.exe
        // 0x4c334d-0x4c3371, EQGraphicsDX9.dll 0x1006ba60-0x1006bb27).
        Weather::Unknown { kind, intensity } => match u8::try_from(kind) {
            Ok(kind) if usize::from(kind) < KINDS.len() => (Some(kind), strength(intensity)),
            // [I] The program indexes past its seven types unchecked.
            _ => return Err(Withheld::UnreadKind),
        },
    };
    Ok((
        world.session_id().ok_or(Withheld::NoSession)?,
        emission::Request {
            kind,
            target,
            revision: world.weather_revision(),
        },
    ))
}
#[allow(clippy::cast_precision_loss)]
fn strength(word: u32) -> f32 {
    // eqgame.exe 0x4c388e-0x4c389f; reinterpret the signed wire word.
    i32::from_ne_bytes(word.to_ne_bytes()) as f32 * 0.01
}

#[derive(Resource)]
pub(super) struct Field {
    epoch: u64,
}
impl Default for Field {
    fn default() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        Self {
            epoch: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        }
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

#[derive(Default)]
struct Quads {
    positions: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
    uvs: Vec<[f32; 2]>,
}

impl Quads {
    /// One sprite from its corners: top left, top right, bottom right and
    /// bottom left, as the texture sits on it.
    fn push_corners(
        &mut self,
        corners: [Vec3; 4],
        color: [f32; 4],
        [left, top, right, bottom]: [f32; 4],
    ) {
        self.uvs
            .extend([[left, top], [right, top], [right, bottom], [left, bottom]]);
        let first = u32::try_from(self.positions.len()).expect("bounded weather mesh");
        self.positions
            .extend(corners.map(|corner| corner.to_array()));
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

/// Keep native emission rules for both installed sprites and the explicitly
/// local absent-install presentation, with one lifecycle and one particle pool.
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
    cameras: Query<(&Camera, &Transform, &Projection), With<OrbitCamera>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut field: ResMut<Field>,
    mut said: Local<Option<Decision>>,
) {
    let weather = visible_weather(
        online.world(),
        &scene,
        options.options.qol.on(Fix::ClearView),
    );
    let camera = cameras.single().ok().filter(|(camera, transform, _)| {
        camera.is_active && transform.translation.is_finite() && transform.rotation.is_finite()
    });
    // One line each time the decision changes, never the player's place.
    let decision = weather.map(|(_, request)| (request.kind, request.revision));
    if *said != Some(decision) {
        *said = Some(decision);
        match weather {
            Ok((_, request)) => debug!(
                kind = ?request.kind, target = request.target, revision = request.revision,
                camera = camera.is_some(), "Precipitation requested"
            ),
            Err(reason) => debug!(?reason, "Precipitation withheld"),
        }
    }
    if let (Ok((admission, request)), Some((view, camera, projection))) = (weather, camera) {
        installed.update(
            (admission, field.epoch),
            request,
            time.delta_secs(),
            camera,
            (projection, pixels(view, projection)),
            cover.0.as_ref(),
            &settings,
            &scene,
            &mut commands,
            &mut meshes,
            &mut materials,
            &mut images,
        );
    } else {
        *field = Field::default();
        installed.clear(&mut commands);
    }
}

/// Screen pixels for one world unit at depth one: half the drawn height over
/// the tangent of half the vertical view angle. None without a perspective
/// view or a drawn size, and then no sprite is widened.
#[allow(clippy::cast_precision_loss)]
fn pixels(camera: &Camera, projection: &Projection) -> Option<f32> {
    let Projection::Perspective(perspective) = projection else {
        return None;
    };
    let height = camera.physical_viewport_size()?.y as f32;
    let scale = height * 0.5 / (perspective.fov * 0.5).tan();
    (scale.is_finite() && scale > 0.0).then_some(scale)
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
