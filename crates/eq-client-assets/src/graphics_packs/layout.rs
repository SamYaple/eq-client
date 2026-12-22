//! Retain the texture references of an installed scene without retaining
//! its geometry or decoded pixels. A fresh load can number images differently:
//! the stock WLD reader shares a table across terrain and object archives,
//! while overlays resolve each archive independently.
use crate::{MaterialMode, TextureAnimation, ZoneAsset, ZonePrimitive};

/// The material inputs that must stay compatible with the existing draws.
pub struct ZoneTextureLayout {
    zone: String,
    names: Vec<String>,
    terrain: Vec<Draw>,
    models: Vec<(String, Vec<Draw>)>,
}

struct Draw {
    mode: MaterialMode,
    texture: Option<usize>,
    sides: Option<bool>,
    animation: Option<TextureAnimation>,
    blend: Option<[usize; 2]>,
}

impl Draw {
    fn new(primitive: &ZonePrimitive, authored: Option<(bool, Option<&TextureAnimation>)>) -> Self {
        Self {
            mode: primitive.material_mode,
            texture: primitive.texture,
            sides: authored.map(|(sides, _)| sides),
            animation: authored.and_then(|(_, animation)| animation).cloned(),
            blend: None,
        }
    }
}

/// New image indices for each original draw role. Unreferenced slots have no
/// mapping. The draw still chooses its own masked or opaque view.
pub struct TextureRemap {
    terrain: Vec<Option<usize>>,
    objects: Vec<Option<usize>>,
}

impl TextureRemap {
    /// Look up the new image for a terrain or water texture.
    #[must_use]
    pub fn terrain(&self, original: usize) -> Option<usize> {
        self.terrain.get(original).copied().flatten()
    }

    /// Look up the new image for an object or door texture.
    #[must_use]
    pub fn object(&self, original: usize) -> Option<usize> {
        self.objects.get(original).copied().flatten()
    }
}

impl ZoneTextureLayout {
    /// Capture the draw references before handing the scene to the renderer.
    #[must_use]
    pub fn capture(zone: &ZoneAsset) -> Self {
        let terrain = zone
            .primitives
            .iter()
            .enumerate()
            .map(|(i, part)| {
                let source = zone.terrain_materials.get(i);
                Draw {
                    blend: source
                        .and_then(|m| m.blend.as_ref())
                        .map(|blend| [blend.second, blend.coverage]),
                    ..Draw::new(part, source.map(|m| (m.double_sided, m.animation.as_ref())))
                }
            })
            .collect();
        let models = zone
            .models
            .iter()
            .map(|model| {
                let draws = model
                    .primitives
                    .iter()
                    .enumerate()
                    .map(|(i, part)| {
                        let source = model.materials.get(i);
                        Draw::new(part, source.map(|m| (m.double_sided, m.animation.as_ref())))
                    })
                    .collect();
                (model.name.clone(), draws)
            })
            .collect();
        Self {
            zone: zone.short_name.clone(),
            names: zone
                .textures
                .iter()
                .map(|texture| texture.name.clone())
                .collect(),
            terrain,
            models,
        }
    }

    /// Resolve every referenced source before publishing any replacement.
    /// A different material layout cannot refresh the existing draws in place.
    /// This only checks the texture bindings. The caller still owns scene identity.
    #[must_use]
    pub fn remap(&self, next: &Self) -> Option<TextureRemap> {
        if self.zone != next.zone || self.models.len() != next.models.len() {
            return None;
        }
        let mut result = TextureRemap {
            terrain: vec![None; self.names.len()],
            objects: vec![None; self.names.len()],
        };
        self.match_draws(next, &self.terrain, &next.terrain, &mut result.terrain)?;
        for ((name, from), (other, to)) in self.models.iter().zip(&next.models) {
            if name != other {
                return None;
            }
            self.match_draws(next, from, to, &mut result.objects)?;
        }
        Some(result)
    }

    fn match_draws(
        &self,
        next: &Self,
        from: &[Draw],
        to: &[Draw],
        slots: &mut [Option<usize>],
    ) -> Option<()> {
        if from.len() != to.len() {
            return None;
        }
        let mut bind = |old: usize, new: usize| {
            if !self
                .names
                .get(old)?
                .eq_ignore_ascii_case(next.names.get(new)?)
            {
                return None;
            }
            // Shared materials must still have a single answer within a role.
            (*slots.get_mut(old)?.get_or_insert(new) == new).then_some(())
        };
        for (before, after) in from.iter().zip(to) {
            if before.mode != after.mode || before.sides != after.sides {
                return None;
            }
            match (before.texture, after.texture) {
                (Some(old), Some(new)) => bind(old, new)?,
                (None, None) => {}
                _ => return None,
            }
            match (before.blend, after.blend) {
                (Some(old), Some(new)) => {
                    for (a, b) in old.into_iter().zip(new) {
                        bind(a, b)?;
                    }
                }
                (None, None) => {}
                _ => return None,
            }
            match (&before.animation, &after.animation) {
                (Some(old), Some(new))
                    if old.frame_millis == new.frame_millis
                        && old.skip_frames == new.skip_frames
                        && old.frames.len() == new.frames.len() =>
                {
                    for (&a, &b) in old.frames.iter().zip(&new.frames) {
                        bind(a, b)?;
                    }
                }
                (None, None) => {}
                _ => return None,
            }
        }
        Some(())
    }
}
