//! A directional sky background and the independently paced reflection it
//! supplies to Better Water. The zone's sky flag and daytime colours stay
//! authoritative, and interiors never acquire a sky dome.
use crate::{camera::OrbitCamera, online::OnlineState};
use bevy::{
    asset::RenderAssetUsages,
    camera::Exposure,
    image::ImageSampler,
    light::Skybox,
    pbr::DistanceFog,
    prelude::*,
    render::render_resource::{
        Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension,
    },
};
use eq_client_core::options::DisplayChoice;
use eq_client_state::options::OptionsState;

const DISPLAY_SIZE: u32 = 96;

/// The sky drawn behind the scene and the reflection the water takes from
/// it, as cube images.
#[derive(Resource, Default)]
pub struct Sky {
    background: Cube,
    reflection: Cube,
    active: bool,
    last_reflection: f64,
    reflection_zone: ReflectionZone,
}

impl Sky {
    /// The sky's reflection, while one is drawn.
    #[must_use]
    pub fn reflection(&self) -> Option<&Handle<Image>> {
        self.active
            .then_some(self.reflection.image.as_ref())
            .flatten()
    }
}

/// The authored Advanced dialog marks the reflection size as applying when
/// the player zones. The update interval can change during the current zone.
#[derive(Default)]
struct ReflectionZone {
    admission: Option<u64>,
    size: u32,
}

impl ReflectionZone {
    fn size(&mut self, admission: Option<u64>, desired: u32) -> u32 {
        if self.size == 0 || self.admission != admission {
            self.admission = admission;
            self.size = desired;
        }
        self.size
    }
}

#[derive(Default)]
struct Cube {
    image: Option<Handle<Image>>,
    size: u32,
    pixels: Vec<Vec3>,
    frame: Option<Frame>,
}

#[derive(Clone, Copy, PartialEq)]
struct Frame {
    admission: Option<u64>,
    backdrop: Vec3,
    horizon: Vec3,
    cloud_phase: Option<f32>,
    /// Whether the camera is under water or lava, whose haze is the horizon.
    under: bool,
}

/// Registers the sky and its refresh after the day's light is set.
pub fn install(app: &mut App) {
    app.init_resource::<Sky>().add_systems(
        Update,
        refresh_sky
            .after(crate::daylight::update)
            .in_set(eq_client_state::Slot::Ahead),
    );
}

/// Redraws the sky behind the scene and its reflection when they change.
#[allow(clippy::type_complexity)] // Value wrappers and world camera query.
pub fn refresh_sky(
    mut commands: Commands,
    options: Res<OptionsState>,
    online: Res<OnlineState>,
    clock: Res<Time>,
    (clear, staged): (Res<ClearColor>, Option<Res<crate::daylight::StagedSky>>),
    view: Query<
        (
            Entity,
            &Projection,
            Option<&DistanceFog>,
            Option<&Skybox>,
            Option<&Exposure>,
            Has<crate::underwater::UnderwaterView>,
        ),
        With<OrbitCamera>,
    >,
    (mut state, mut images): (ResMut<Sky>, ResMut<Assets<Image>>),
) {
    let Ok((camera, projection, fog, current, exposure, under)) = view.single() else {
        state.active = false;
        return;
    };
    let settings = &options.options.presentation;
    let mode = settings.selected(DisplayChoice::Sky);
    let world = online.world();
    let size = state
        .reflection_zone
        .size(world.session_id(), settings.reflection_size());
    let outdoor = (world.in_world() || world.sky().is_none())
        && crate::daylight::drawn_sky(world, staged.as_deref()).is_some_and(|sky| sky.sky != 0);
    let showing = outdoor && mode != 0 && matches!(projection, Projection::Perspective(_));
    state.active = showing
        && options
            .options
            .qol
            .on(eq_client_core::qol::Fix::BetterWater);
    if !showing {
        if current.is_some() {
            commands.entity(camera).remove::<Skybox>();
        }
        state.reflection.frame = None;
        return;
    }

    let tone = |color: Color| {
        let c = color.to_srgba();
        Vec3::new(c.red, c.green, c.blue)
    };
    let frame = Frame {
        admission: world.session_id(),
        backdrop: tone(clear.0),
        horizon: fog.map_or_else(|| tone(clear.0), |fog| tone(fog.color)),
        // Quarter-second sky animation steps keep the background visible
        // and moving independently of the water's reflection cadence.
        cloud_phase: (mode == 2).then(|| (clock.elapsed_secs_wrapped() * 4.0).floor() / 88.0),
        under,
    };
    let background = state.background.update(DISPLAY_SIZE, frame, &mut images);
    // Bevy's sky shader multiplies the cubemap by physical camera exposure.
    // These texels already encode the intended scene color, like ClearColor.
    let brightness = exposure
        .map_or_else(Exposure::default, |value| *value)
        .exposure()
        .recip();
    if current.is_none_or(|current| {
        current.image.as_ref() != Some(&background)
            || current.brightness.to_bits() != brightness.to_bits()
    }) {
        commands.entity(camera).insert(Skybox {
            image: Some(background),
            brightness,
            ..default()
        });
    }
    if state.active {
        let now = clock.elapsed_secs_f64();
        let fresh = state.reflection.frame.is_none_or(|previous| {
            previous.admission != frame.admission || previous.under != frame.under
        }) || state.reflection.size != size;
        if fresh || now - state.last_reflection >= settings.reflection_interval() {
            state.reflection.update(size, frame, &mut images);
            state.last_reflection = now;
        }
    } else {
        state.reflection.frame = None;
    }
}

impl Cube {
    fn update(&mut self, size: u32, frame: Frame, images: &mut Assets<Image>) -> Handle<Image> {
        let same_size = size == self.size;
        if same_size
            && self.frame == Some(frame)
            && let Some(image) = &self.image
        {
            return image.clone();
        }
        if !same_size {
            self.size = size;
            self.pixels = directions(size);
        }
        let mut bytes = Vec::with_capacity(self.pixels.len() * 4);
        for direction in &self.pixels {
            bytes.extend(shade(*direction, frame));
        }
        self.frame = Some(frame);
        if same_size
            && let Some(handle) = &self.image
            && let Some(mut image) = images.get_mut(handle.id())
        {
            image.data = Some(bytes);
            return handle.clone();
        }

        let mut image = Image::new(
            Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 6,
            },
            TextureDimension::D2,
            bytes,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        );
        image.texture_view_descriptor = Some(TextureViewDescriptor {
            dimension: Some(TextureViewDimension::Cube),
            ..default()
        });
        image.sampler = ImageSampler::linear();
        let handle = images.add(image);
        self.image = Some(handle.clone());
        handle
    }
}

/// WGPU's cube order is +X,-X,+Y,-Y,+Z,-Z. The same cube is sampled by
/// Bevy's skybox and by the water shader.
#[allow(clippy::cast_precision_loss)] // Edge lengths are small.
fn directions(size: u32) -> Vec<Vec3> {
    (0..6)
        .flat_map(|face| {
            (0..size).flat_map(move |row| {
                (0..size).map(move |col| {
                    let coordinate = |value| 2.0 * (value as f32 + 0.5) / size as f32 - 1.0;
                    let (u, v) = (coordinate(col), coordinate(row));
                    match face {
                        0 => Vec3::new(1.0, -v, -u),
                        1 => Vec3::new(-1.0, -v, u),
                        2 => Vec3::new(u, 1.0, v),
                        3 => Vec3::new(u, -1.0, -v),
                        4 => Vec3::new(u, -v, 1.0),
                        _ => Vec3::new(-u, -v, -1.0),
                    }
                    .normalize()
                })
            })
        })
        .collect()
}

fn shade(direction: Vec3, frame: Frame) -> [u8; 4] {
    let rising = direction.y.clamp(0.0, 1.0).sqrt();
    let zenith = frame.backdrop * Vec3::new(0.63, 0.75, 0.95);
    let mut sky = frame.horizon.lerp(zenith, rising);
    if let Some(phase) = frame.cloud_phase {
        // Two direction-continuous cloud bands. The horizon stays in the
        // fog colour. Brightness follows the zone's own daylight colours.
        let drift = direction + Vec3::new(phase, 0.0, -phase * 0.4);
        let low = (drift.dot(Vec3::new(8.0, 3.0, 6.0)) + 0.8 * (drift.z * 11.0).sin()).sin();
        let high = (drift.dot(Vec3::new(-17.0, 5.0, 12.0))).sin();
        let cloud = (low * 0.67 + high * 0.33 - 0.18).clamp(0.0, 0.6) * rising;
        let light = frame.backdrop.max_element();
        sky = sky.lerp(Vec3::new(0.86, 0.90, 0.96) * light, cloud);
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let pack = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    [pack(sky.x), pack(sky.y), pack(sky.z), 255]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sky_reflection_size_latches_until_the_next_admission() {
        let mut zone = ReflectionZone::default();
        assert_eq!(zone.size(Some(2), 64), 64);
        assert_eq!(zone.size(Some(2), 256), 64);
        assert_eq!(zone.size(Some(3), 256), 256);
    }

    #[test]
    fn sky_cube_draws_six_faces_and_reuses_the_handle_until_reflection_size_changes() {
        let mut images = Assets::default();
        let mut cube = Cube::default();
        let simple = Frame {
            admission: Some(2),
            backdrop: Vec3::new(0.4, 0.5, 0.7),
            horizon: Vec3::new(0.5, 0.6, 0.8),
            cloud_phase: None,
            under: false,
        };
        let first = cube.update(32, simple, &mut images);
        assert_eq!(
            images.get(&first).unwrap().data.as_ref().unwrap().len(),
            32 * 32 * 6 * 4
        );
        let complex = Frame {
            cloud_phase: Some(0.1),
            ..simple
        };
        let before = images.get(&first).unwrap().data.clone();
        assert_eq!(cube.update(32, complex, &mut images), first);
        assert_ne!(images.get(&first).unwrap().data, before);
        let resized = cube.update(64, complex, &mut images);
        assert_ne!(resized, first);
        assert_eq!(
            images.get(&resized).unwrap().data.as_ref().unwrap().len(),
            64 * 64 * 6 * 4
        );
    }
}
