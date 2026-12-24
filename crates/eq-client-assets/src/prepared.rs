//! The optional image table passed back by the renderer. Archive geometry,
//! material references and even missing image requests still use the ordinary
//! reader. Only the image loads previously resolved are short-circuited.
use super::{
    BlockFormat, GraphicsPacks, LoadError, TextureIndex, ZoneAsset, ZoneLayout, ZoneTexture,
    archives,
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

/// One draw image, including its complete mip chain.
#[derive(Clone, Debug)]
pub struct Texture {
    /// Source member.
    pub name: String,
    /// Base width.
    pub width: u32,
    /// Base height.
    pub height: u32,
    /// None means RGBA8.
    pub blocks: Option<BlockFormat>,
    /// Drawn image, largest level first.
    pub opaque: Vec<u8>,
    /// Optional separately colour-keyed RGBA8 image.
    pub masked: Option<Vec<u8>>,
}

/// Texture indices are shared across S3Ds without overlays. With overlays
/// the object table starts afresh, but still follows the terrain in storage.
#[derive(Clone, Debug, Default)]
pub struct Textures {
    /// Index of the first image from the object archive.
    pub objects_start: usize,
    /// Shared across clones of the scene until upload.
    pub images: Arc<Vec<Texture>>,
}

impl Textures {
    pub(crate) fn names(&self, decoded: &[ZoneTexture]) -> Vec<String> {
        if self.images.is_empty() {
            decoded.iter().map(|t| t.name.clone()).collect()
        } else {
            self.images.iter().map(|t| t.name.clone()).collect()
        }
    }
    pub(super) fn terrain(&self, index: &mut TextureIndex) {
        for (i, t) in self.images.iter().enumerate().take(self.objects_start) {
            index.entries.insert(t.name.clone(), i);
        }
    }
    pub(super) fn objects(mut self, index: &mut TextureIndex, count: usize) -> Self {
        if self.images.is_empty() {
            self.objects_start = count;
        } else {
            for (i, t) in self.images.iter().enumerate().skip(self.objects_start) {
                index.entries.insert(t.name.clone(), i);
            }
        }
        self
    }

    /// Re-read all live zone data with previously prepared texture indices.
    /// If the reader finds additional images the caller must retry uncached.
    ///
    /// # Errors
    /// As for the normal reader.
    pub fn load(
        self,
        directory: &Path,
        name: &str,
        layout: ZoneLayout,
        ids: &[String],
    ) -> Result<ZoneAsset, LoadError> {
        let name = super::zone_name(name)?;
        let packs = GraphicsPacks::open(directory, ids).map_err(LoadError::GraphicsPack)?;
        super::read_zone(
            directory,
            (name, layout),
            super::Textures::Realize,
            &packs,
            self,
        )
    }
}

/// Effective layout and ordered files determining texture and geometry content.
/// None when individual loose overrides or descriptors must be consulted.
/// Dynamic sky and time-of-day lighting are separate from these archives.
#[must_use]
pub fn sources(
    directory: &Path,
    name: &str,
    layout: ZoneLayout,
    ids: &[String],
) -> Option<(ZoneLayout, Vec<PathBuf>)> {
    let name = super::zone_name(name).ok()?;
    let source = super::zone_source(directory, name, layout).ok()?;
    if source.is_eqg() {
        return (ids.is_empty() && archives::loose_descriptor(source.path()).is_none())
            .then(|| (source.layout(), vec![source.path().to_owned()]));
    }
    let packs = GraphicsPacks::open(directory, ids).ok()?;
    let mut paths = vec![source.path().to_owned()];
    paths.extend(packs.packed(&archives::s3d_name(archives::zone(name)))?);
    let stem = archives::zone_objects(name);
    let objects = archives::path(directory, &stem);
    if objects.try_exists().ok()? {
        paths.push(objects);
        paths.extend(packs.packed(&archives::s3d_name(&stem))?);
    }
    Some((source.layout(), paths))
}
