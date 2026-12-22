//! Installed precipitation, scoped to the current scene/admission.
use super::COLORS;
use super::emission::{Particles, Request};
use crate::{
    SceneInfo, ViewerSettings,
    background::Background,
    sprites::{Quads, Sprites},
};
use bevy::{asset::RenderAssetUsages, light::NotShadowCaster, picking::Pickable, prelude::*};
use eq_client_assets::precipitation::{self, Appearance, Definitions, Falling, Kind};
use eq_client_core::movement::CollisionWorld;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
struct Key {
    admission: (u64, u64),
    zone: String,
    directory: Option<PathBuf>,
}
#[derive(Default)]
pub(super) struct Runtime {
    key: Option<Key>,
    read: Background<std::io::Result<Option<Definitions>>>,
    state: State,
    particles: Particles,
    /// Each texture's material, and its sprites once it has any.
    batches: Vec<(Handle<StandardMaterial>, Option<Sprites>)>,
}
#[derive(Default)]
enum State {
    #[default]
    Unavailable,
    Reading,
    Ready(Box<Definitions>),
    Failed,
}

impl Runtime {
    pub(super) fn clear(&mut self, commands: &mut Commands) {
        for sprites in self.batches.drain(..).filter_map(|(_, drawn)| drawn) {
            commands.entity(sprites.entity).despawn();
        }
        *self = Self::default();
    }
    fn prepare(
        &mut self,
        admission: (u64, u64),
        zone: &str,
        directory: Option<&Path>,
        commands: &mut Commands,
    ) {
        let key = Key {
            admission,
            zone: zone.to_ascii_lowercase(),
            directory: directory.map(Path::to_owned),
        };
        if self.key.as_ref() != Some(&key) {
            self.clear(commands);
            if key.directory.is_none() {
                self.key = Some(key);
                self.state = State::Ready(Box::new(fallback()));
                return;
            }
            let folder = key.directory.clone();
            let name = key.zone.clone();
            self.read.start(admission.0, move || {
                folder.map_or(Ok(None), |folder| precipitation::read(&folder, &name))
            });
            self.key = Some(key);
            self.state = State::Reading;
        }
        if let Some(result) = self.read.poll(Some(admission.0)) {
            self.state = match result {
                Ok(Some(definitions)) => {
                    for diagnostic in &definitions.diagnostics {
                        warn!("Precipitation entry unavailable: {diagnostic}");
                    }
                    debug!(
                        file = ?definitions.source.file_name(),
                        rain = definitions.kinds[0].falling.len(),
                        snow = definitions.kinds[1].falling.len(),
                        images = definitions.textures.len(),
                        "Precipitation definitions ready"
                    );
                    State::Ready(Box::new(definitions))
                }
                Ok(None) => State::Ready(Box::new(fallback())),
                Err(error) => {
                    warn!("Precipitation configuration unavailable: {error}");
                    State::Failed
                }
            };
        }
    }
    /// Draw installed definitions, or explicit local art when no directory exists.
    /// Pending/failed reads do not become a successful fallback read.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn update(
        &mut self,
        admission: (u64, u64),
        request: Request,
        dt: f32,
        camera: &Transform,
        (projection, pixels): (&Projection, Option<f32>),
        world: Option<&CollisionWorld>,
        settings: &ViewerSettings,
        scene: &SceneInfo,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
        images: &mut Assets<Image>,
    ) {
        self.prepare(
            admission,
            &scene.zone_name,
            settings.0.eq_directory.as_deref(),
            commands,
        );
        let State::Ready(definitions) = &self.state else {
            return;
        };
        if self.batches.is_empty() {
            self.batches = definitions
                .textures
                .iter()
                .map(|pixels| {
                    let image = images.add(image(pixels));
                    let material = materials.add(StandardMaterial {
                        base_color_texture: Some(image),
                        alpha_mode: AlphaMode::Blend,
                        cull_mode: None,
                        unlit: true,
                        ..default()
                    });
                    (material, None)
                })
                .collect();
        }
        // [I] Native camera scalar accessor semantics remain unresolved. Use
        // this camera's horizontal direction as the local scalar adapter.
        let forward = camera.rotation * Vec3::NEG_Z;
        let scalar = forward.x.atan2(-forward.z) * 512.0 / std::f32::consts::TAU;
        self.particles
            .step(definitions, request, camera.translation, scalar, world, dt);
        let quads = geometry(&self.particles, definitions, camera, projection, pixels);
        let place = Transform::from_translation(camera.translation);
        for ((material, drawn), quads) in self.batches.iter_mut().zip(quads) {
            Sprites::draw(drawn, quads, commands, meshes, || {
                Some((
                    MeshMaterial3d(material.clone()),
                    place,
                    NotShadowCaster,
                    Pickable::IGNORE,
                ))
            });
            if let Some(sprites) = drawn {
                commands.entity(sprites.entity).insert(place);
            }
        }
    }
}
fn image(pixels: &eq_client_assets::ZoneTexture) -> Image {
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    Image::new(
        Extent3d {
            width: pixels.width,
            height: pixels.height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels.rgba8.clone(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

fn geometry(
    particles: &Particles,
    definitions: &Definitions,
    camera: &Transform,
    projection: &Projection,
    pixels: Option<f32>,
) -> Vec<Quads> {
    let mut batches: Vec<_> = (0..definitions.textures.len())
        .map(|_| Quads::default())
        .collect();
    for drop in &particles.active {
        // EQGraphicsDX9.dll 0x1006cc53-0x1006cc78. Depth rejection,
        // not a radial distance fade or an alpha ramp on existing drops.
        let depth = (drop.position - camera.translation).dot(camera.rotation * Vec3::NEG_Z);
        let far = match projection {
            Projection::Perspective(value) => value.far,
            Projection::Orthographic(value) => value.far,
            // [I] Custom projections do not expose a known weather far value.
            Projection::Custom(_) => f32::INFINITY,
        };
        if depth < 2.5 || depth > far {
            continue;
        }
        let Some(kind) = definitions.kinds.get(drop.kind) else {
            continue;
        };
        let appearance = if drop.splashing {
            drop.contact
                .and_then(|(variant, _)| kind.splashing.get(variant))
                .map(|splash| &splash.appearance)
        } else {
            kind.falling
                .get(drop.variant)
                .map(|falling| &falling.appearance)
        };
        let Some(appearance) = appearance else {
            continue;
        };
        let Some(batch) = appearance
            .texture
            .and_then(|texture| batches.get_mut(texture))
        else {
            continue;
        };
        let Some(color) = COLORS.get(drop.kind).copied() else {
            continue;
        };
        let [left, top, right, bottom] = appearance.uv(drop.age);
        batch.push(
            corners(appearance, camera, drop.position, pixels)
                .map(|corner| corner - camera.translation),
            [[left, top], [right, top], [right, bottom], [left, bottom]],
            color,
        );
    }
    batches
}
fn fallback() -> Definitions {
    // [I] Explicit local absent-install art/settings, never loader defaults or
    // claims about the native runtime supplier. Same emission model as DDS.
    let appearance = |width, height| Appearance {
        width,
        height,
        rate: 1.0,
        frames: 0,
        orientation: 0,
        texture: Some(0),
    };
    let kind = |width, height, speed| Kind {
        falling: vec![Falling {
            appearance: appearance(width, height),
            max_speed: speed,
            acceleration: 0.0,
        }],
        splashing: Vec::new(),
    };
    Definitions {
        source: PathBuf::new(),
        // [I] No local art for the other types: they draw nothing without
        // an installation.
        kinds: [
            kind(0.08, 1.8, 110.0),
            kind(0.26, 0.22, 12.0),
            Kind::default(),
            Kind::default(),
            Kind::default(),
            Kind::default(),
            Kind::default(),
        ],
        textures: vec![eq_client_assets::ZoneTexture {
            name: "local-weather-white".into(),
            width: 1,
            height: 1,
            rgba8: vec![255; 4],
            color_key: None,
            compressed: None,
        }],
        diagnostics: Vec::new(),
    }
}
/// A sprite's world corners (top left, top right, bottom right, bottom
/// left) from its particle's position, which is a corner or an end and never
/// the centre (`EQGraphicsDX9.dll` 0x1006cd23-0x1006d003). `pixels` is the
/// screen size of one world unit at depth one.
fn corners(
    appearance: &Appearance,
    camera: &Transform,
    position: Vec3,
    pixels: Option<f32>,
) -> [Vec3; 4] {
    let right = camera.rotation * Vec3::X;
    let depth = |point: Vec3| (point - camera.translation).dot(camera.rotation * Vec3::NEG_Z);
    // A width that would draw under three quarters of a pixel draws one
    // pixel wide. At exactly three quarters, and above, it is kept. The
    // height is never changed.
    let wide = pixels.map_or(appearance.width, |pixels| {
        if appearance.width * pixels / depth(position) < 0.75 {
            depth(position) / pixels
        } else {
            appearance.width
        }
    });
    match appearance.orientation {
        // A streak from the particle up against the fall, as wide on screen
        // at both ends, to the screen's right of them.
        1 => {
            let top = position + Vec3::Y * appearance.height;
            let across = pixels.map_or(wide, |_| wide * depth(top) / depth(position));
            [top, top + right * across, position + right * wide, position]
        }
        // Flat on the world's plane, from a corner: the height along the
        // world's X and the width against its Y. No least width.
        // [I] Which corner carries which texture corner is unread.
        2 => {
            let along = Vec3::from_array(eq_client_core::render_vector([1.0, 0.0, 0.0]))
                * appearance.height;
            let across = Vec3::from_array(eq_client_core::render_vector([0.0, -1.0, 0.0]))
                * appearance.width;
            [
                position + along,
                position + along + across,
                position + across,
                position,
            ]
        }
        // Facing the camera, right and down from the particle.
        _ => {
            let down = camera.rotation * Vec3::NEG_Y * appearance.height;
            [
                position,
                position + right * wide,
                position + right * wide + down,
                position + down,
            ]
        }
    }
}
#[cfg(test)]
mod tests;
