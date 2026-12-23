//! Keep a model's logical request separate from the physical S3D that won.
//! An explicit refresh must be able to find a different archive or restore stock.
use super::{CharacterArchives, CharacterAsset, CreationAppearance, LoadError, load_from, model};
use crate::{GraphicsPacks, graphics_packs::ModelSource};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

pub(super) type Sources = Arc<Mutex<HashMap<(PathBuf, GraphicsPacks), Vec<ModelSource>>>>;

impl CharacterArchives {
    fn selected(&self, packs: &GraphicsPacks) -> Self {
        Self {
            packs: packs.clone(),
            model_overlay: std::sync::OnceLock::new(),
            ..self.clone()
        }
    }

    pub(super) fn candidates(&self, path: &Path) -> Result<Vec<ModelSource>, LoadError> {
        let rows = self.sources_for(path)?;
        if rows.len() > 1 {
            self.model_overlay.get_or_init(|| ());
        }
        Ok(rows)
    }

    fn sources_for(&self, path: &Path) -> Result<Vec<ModelSource>, LoadError> {
        if !self.packs.selected() {
            return Ok(vec![ModelSource {
                path: path.into(),
                images: GraphicsPacks::default(),
            }]);
        }
        let key = (path.to_owned(), self.packs.clone());
        if let Some(cached) = self
            .sources
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&key)
        {
            return Ok(cached.clone());
        }
        // Never hold the catalog lock across file I/O.
        let rows = self.packs.model_sources(path)?;
        self.sources
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, rows.clone());
        Ok(rows)
    }
}

#[derive(Clone, Debug)]
pub(super) enum Request {
    Single(PathBuf),
    Classic(PathBuf, Option<String>),
    Creation(PathBuf, CreationAppearance),
}

impl Request {
    pub(super) fn load(
        self,
        name: &str,
        parsed: &CharacterArchives,
        packs: &GraphicsPacks,
    ) -> Result<CharacterAsset, LoadError> {
        let reader = parsed.selected(packs);
        let mut asset = self.resolve(name, &reader)?;
        let selected = reader.model_overlay.get().is_some();
        // Movement and collision always use the installed hierarchy and
        // classic height, even if a pack changes the visible skeleton.
        let height = if selected {
            let stock = self.resolve(name, parsed).ok();
            asset.collision_definition = stock
                .as_ref()
                .and_then(CharacterAsset::collision_definition);
            stock.as_ref().map(CharacterAsset::height)
        } else {
            Some(asset.height())
        };
        asset.origin = Some(Box::new(Origin {
            request: self,
            height,
            selected,
        }));
        Ok(asset)
    }

    fn resolve(&self, name: &str, parsed: &CharacterArchives) -> Result<CharacterAsset, LoadError> {
        match self {
            Self::Single(path) => model::load_with_donors(path, name, &[], parsed),
            Self::Classic(root, zone) => {
                let mut stems = Vec::new();
                if let Some(zone) = zone {
                    stems.push(crate::archives::zone_characters(crate::zone_name(zone)?));
                }
                stems.extend(crate::archives::global_characters());
                load_from(root, stems, name, parsed)
                    .or_else(|classic| model::load_eqg(root, zone.as_deref(), name).ok_or(classic))
            }
            Self::Creation(root, look) => model::creation(root, name, *look, parsed),
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct Origin {
    request: Request,
    height: Option<f32>,
    selected: bool,
}

impl CharacterAsset {
    /// Height of the installed model, independent of visual overrides.
    #[must_use]
    pub fn installed_height(&self) -> f32 {
        self.origin
            .as_ref()
            .map_or_else(|| self.height(), |o| o.height.unwrap_or(6.0))
    }

    /// Has this read encountered a model archive, beyond image overlays?
    #[must_use]
    pub fn has_model_overlay(&self) -> bool {
        self.origin.as_ref().is_some_and(|o| o.selected)
    }

    /// No installed model could supply this visual when it was loaded.
    #[must_use]
    pub fn pack_only(&self) -> bool {
        self.origin.as_ref().is_some_and(|o| o.height.is_none())
    }

    /// Re-evaluate the original request using the new selection and this
    /// refresh's own parse cache.
    ///
    /// # Errors
    /// Returns a load error if the requested model is no longer available.
    pub fn reload_model(
        &self,
        parsed: &CharacterArchives,
        packs: &GraphicsPacks,
    ) -> Result<Self, LoadError> {
        if let Some(origin) = &self.origin {
            return origin.request.clone().load(&self.name, parsed, packs);
        }
        self.reloaded_graphics(packs)
    }
}
