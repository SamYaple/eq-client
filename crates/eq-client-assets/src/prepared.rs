//! Immutable texture images shared between a preview and its zone entry.
use super::{BlockFormat, GraphicsPacks, ZoneLayout, ZoneTexture, archives};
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

/// All draw images in the decoded texture order.
#[derive(Clone, Debug, Default)]
pub struct Textures {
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
