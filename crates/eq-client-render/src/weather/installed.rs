//! Installed precipitation, scoped to the current scene/admission.
use super::{COVER_REACH, FADE_SECONDS, FALL_START, LOOK_AHEAD, Quads, RAIN, SNOW, VOLUME, sample};
use crate::{SceneInfo, ViewerSettings, background::Background};
use bevy::{
    asset::RenderAssetUsages, camera::visibility::NoFrustumCulling, light::NotShadowCaster,
    mesh::PrimitiveTopology, picking::Pickable, prelude::*,
};
use eq_client_assets::precipitation::{self, Appearance, Definitions};
use eq_client_core::movement::CollisionWorld;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
struct Key {
    admission: (u64, u64),
    zone: String,
    directory: PathBuf,
}
#[derive(Default)]
pub(super) struct Runtime {
    key: Option<Key>,
    read: Background<std::io::Result<Option<Definitions>>>,
    state: State,
    particles: Particles,
    drawn: Vec<Drawn>,
    materials: Vec<Handle<StandardMaterial>>,
}
#[derive(Default)]
enum State {
    #[default]
    Unavailable,
    Reading,
    Ready(Box<Definitions>),
    Failed,
}
struct Drawn {
    entity: Entity,
    mesh: Handle<Mesh>,
    texture: usize,
}

impl Runtime {
    pub(super) fn clear(&mut self, commands: &mut Commands) {
        self.hide(commands);
        *self = Self::default();
    }
    fn hide(&mut self, commands: &mut Commands) {
        for drawn in self.drawn.drain(..) {
            commands.entity(drawn.entity).despawn();
        }
    }
    fn prepare(
        &mut self,
        admission: (u64, u64),
        zone: &str,
        directory: &Path,
        commands: &mut Commands,
    ) {
        let key = Key {
            admission,
            zone: zone.to_ascii_lowercase(),
            directory: directory.to_owned(),
        };
        if self.key.as_ref() != Some(&key) {
            self.clear(commands);
            let folder = key.directory.clone();
            let name = key.zone.clone();
            self.read
                .start(admission.0, move || precipitation::read(&folder, &name));
            self.key = Some(key);
            self.state = State::Reading;
        }
        if let Some(result) = self.read.poll(Some(admission.0)) {
            self.state = match result {
                Ok(Some(definitions)) => {
                    for diagnostic in &definitions.diagnostics {
                        warn!("Precipitation entry unavailable: {diagnostic}");
                    }
                    State::Ready(Box::new(definitions))
                }
                Ok(None) => State::Unavailable,
                Err(error) => {
                    warn!("Precipitation configuration unavailable: {error}");
                    State::Failed
                }
            };
        }
    }
    /// Returns true while the installation owns rendering, including a pending
    /// or failed read. Only a genuinely absent folder uses the local fallback.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn update(
        &mut self,
        admission: (u64, u64),
        density: [f32; 2],
        dt: f32,
        camera: &Transform,
        world: Option<&CollisionWorld>,
        settings: &ViewerSettings,
        scene: &SceneInfo,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
        images: &mut Assets<Image>,
    ) -> bool {
        let Some(directory) = settings.0.eq_directory.as_deref() else {
            self.clear(commands);
            return false;
        };
        self.prepare(admission, &scene.zone_name, directory, commands);
        let State::Ready(definitions) = &self.state else {
            return !matches!(self.state, State::Unavailable);
        };
        if self.materials.is_empty() {
            self.materials = definitions
                .textures
                .iter()
                .map(|pixels| {
                    let image = images.add(image(pixels));
                    materials.add(StandardMaterial {
                        base_color_texture: Some(image),
                        alpha_mode: AlphaMode::Blend,
                        cull_mode: None,
                        unlit: true,
                        ..default()
                    })
                })
                .collect();
        }
        self.particles.step(definitions, density, camera, world, dt);
        let batches = self.particles.geometry(definitions, camera);
        for (texture, quads) in batches.into_iter().enumerate() {
            let Some(material) = self.materials.get(texture) else {
                continue;
            };
            if let Some(old) = self.drawn.iter().find(|old| old.texture == texture) {
                if let Some(mut mesh) = meshes.get_mut(&old.mesh) {
                    quads.write(&mut mesh);
                }
                commands
                    .entity(old.entity)
                    .insert(Transform::from_translation(camera.translation));
            } else if !quads.indices.is_empty() {
                let mut mesh = Mesh::new(
                    PrimitiveTopology::TriangleList,
                    RenderAssetUsages::default(),
                );
                quads.write(&mut mesh);
                let mesh = meshes.add(mesh);
                let entity = commands
                    .spawn((
                        Mesh3d(mesh.clone()),
                        MeshMaterial3d(material.clone()),
                        Transform::from_translation(camera.translation),
                        NoFrustumCulling,
                        NotShadowCaster,
                        Pickable::IGNORE,
                    ))
                    .id();
                self.drawn.push(Drawn {
                    entity,
                    mesh,
                    texture,
                });
            }
        }
        true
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

#[derive(Default)]
struct Particles {
    drops: Vec<Drop>,
    density: [f32; 2],
    seed: u32,
}
struct Drop {
    kind: usize,
    variant: usize,
    position: Vec3,
    stop: f32,
    speed: f32,
    age: f32,
    contact: Option<(usize, f32)>,
}
impl Particles {
    fn step(
        &mut self,
        definitions: &Definitions,
        target: [f32; 2],
        camera: &Transform,
        world: Option<&CollisionWorld>,
        dt: f32,
    ) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        // Existing local emission policy; density/spawn/pool behavior is a
        // separate follow-up. Configured rate animates images, not births.
        for (density, target) in self.density.iter_mut().zip(target) {
            *density += (target - *density).clamp(-dt / FADE_SECONDS, dt / FADE_SECONDS);
        }
        self.drops.retain_mut(|drop| drop.advance(definitions, dt));
        for (kind, limit) in [RAIN.limit, SNOW.limit].into_iter().enumerate() {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let desired = (self.density[kind] * f32::from(limit)).ceil() as usize;
            let existing = self.drops.iter().filter(|drop| drop.kind == kind).count();
            if existing > desired {
                let mut kept = 0;
                self.drops.retain(|drop| {
                    if drop.kind != kind {
                        return true;
                    }
                    kept += 1;
                    kept <= desired
                });
            }
            for _ in existing..desired {
                if let Some(drop) = self.birth(definitions, kind, camera, world) {
                    self.drops.push(drop);
                }
            }
        }
    }
    fn birth(
        &mut self,
        definitions: &Definitions,
        kind: usize,
        camera: &Transform,
        world: Option<&CollisionWorld>,
    ) -> Option<Drop> {
        let variants = &definitions.kinds.get(kind)?.falling;
        if variants.is_empty() {
            return None;
        }
        let variant = choose(&mut self.seed, variants.len());
        let falling = variants.get(variant)?;
        let center = camera.translation + camera.rotation * Vec3::NEG_Z * LOOK_AHEAD;
        let radial_sample = sample(&mut self.seed);
        let position = center
            + (Vec3::new(
                radial_sample,
                sample(&mut self.seed),
                sample(&mut self.seed),
            ) - Vec3::splat(0.5))
                * VOLUME;
        // The inherited common upper bound is replaced by a per-spawn line
        // in W2. Contact appearance and lifetime already use the selected INI.
        let top = camera.translation.y + FALL_START + COVER_REACH;
        let stop = world
            .and_then(|world| {
                world.ray_distance(
                    Vec3::new(position.x, top, position.z),
                    Vec3::NEG_Y,
                    COVER_REACH * 2.0,
                )
            })
            .map_or(camera.translation.y - VOLUME.y * 0.5, |distance| {
                top - distance + 0.05
            });
        // EQGraphicsDX9.dll 0x1006deb7-0x1006dfa5.
        let speed = (1.0 - radial_sample).powi(2) * falling.max_speed;
        let splashes = &definitions.kinds.get(kind)?.splashing;
        let contact = if splashes.is_empty() {
            None
        } else {
            let variant = choose(&mut self.seed, splashes.len());
            let splash = splashes.get(variant)?;
            (sample(&mut self.seed) <= splash.chance).then_some((variant, splash.life))
        };
        Some(Drop {
            kind,
            variant,
            position,
            stop,
            speed,
            age: 0.0,
            contact,
        })
    }
    fn geometry(&self, definitions: &Definitions, camera: &Transform) -> Vec<Quads> {
        let mut batches: Vec<_> = (0..definitions.textures.len())
            .map(|_| Quads::default())
            .collect();
        for drop in &self.drops {
            let Some(kind) = definitions.kinds.get(drop.kind) else {
                continue;
            };
            let appearance = if drop.position.y <= drop.stop {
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
            let (right, up) = axes(appearance, camera);
            let color = if drop.kind == 0 {
                RAIN.color
            } else {
                SNOW.color
            };
            // [I] Runtime color supplier endpoints remain unresolved; these
            // are this renderer's existing colors, not installed/native RGB.
            batch.push_uv(
                drop.position - camera.translation,
                right,
                up,
                color,
                appearance.uv(drop.age),
            );
        }
        batches
    }
}
impl Drop {
    fn advance(&mut self, definitions: &Definitions, dt: f32) -> bool {
        self.age += dt;
        if self.position.y <= self.stop {
            let Some((_, life)) = &mut self.contact else {
                return false;
            };
            *life -= dt;
            return *life > 0.0;
        }
        let Some(falling) = definitions
            .kinds
            .get(self.kind)
            .and_then(|kind| kind.falling.get(self.variant))
        else {
            return false;
        };
        // eqgame.exe 0x4c37c5; EQGraphicsDX9.dll 0x1006c6b0.
        // Normalized native (0, 0, -1) maps to renderer -Y.
        self.position.y -=
            precipitation::advance(&mut self.speed, falling.acceleration, falling.max_speed, dt);
        if self.position.y <= self.stop {
            self.position.y = self.stop;
            self.age = 0.0;
            return self.contact.is_some_and(|(_, life)| life > 0.0);
        }
        true
    }
}
fn choose(seed: &mut u32, count: usize) -> usize {
    // [I] The existing local random stream is not the native shared seed.
    let _ = sample(seed);
    (*seed >> 16) as usize % count
}
fn axes(appearance: &Appearance, camera: &Transform) -> (Vec3, Vec3) {
    // EQGraphicsDX9.dll 0x1006cd5b-0x1006d003. [I] The world-quad projection
    // adapter uses centered quads and does not reproduce the native screen
    // anchoring or minimum screen-pixel width.
    let (right, up) = match appearance.orientation {
        1 => (
            (camera.rotation * Vec3::NEG_Z)
                .cross(Vec3::Y)
                .normalize_or(camera.rotation * Vec3::X),
            Vec3::Y,
        ),
        2 => (Vec3::NEG_Z, Vec3::X),
        _ => (camera.rotation * Vec3::X, camera.rotation * Vec3::Y),
    };
    (right * appearance.width * 0.5, up * appearance.height * 0.5)
}
#[cfg(test)]
mod tests;
