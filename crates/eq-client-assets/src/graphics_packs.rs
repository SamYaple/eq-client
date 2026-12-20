//! Read-only replacements for textures requested by the original materials.
//! Opening an overlay never hands an archive or a path to a world reader.

use crate::{
    ZoneTexture, decode_texture,
    pack_paths::{directories, directory, invalid, metadata, reserved},
};
use libeq::pfs::PfsReader;
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};

/// Read one complete asset. If a selected overlay fails, report it and
/// retry the same asset once with the installation alone. A missing model
/// or an error in the original data retains its ordinary meaning.
///
/// # Errors
/// Returns the load error when the installation cannot supply the asset.
pub fn read_textures<T>(
    packs: &[String],
    mut load: impl FnMut(&[String]) -> Result<T, crate::LoadError>,
    report: impl FnOnce(&io::Error),
) -> Result<T, crate::LoadError> {
    let result = load(packs);
    if packs.is_empty() {
        return result;
    }
    retry_pack_error(result, || load(&[]), report)
}

// An outfit keeps a reader with its character rather than reopening pack IDs.
pub(crate) fn retry_pack_error<T>(
    result: Result<T, crate::LoadError>,
    installed: impl FnOnce() -> Result<T, crate::LoadError>,
    report: impl FnOnce(&io::Error),
) -> Result<T, crate::LoadError> {
    match result {
        Err(crate::LoadError::GraphicsPack(error)) => {
            report(&error);
            installed()
        }
        result => result,
    }
}

/// A launcher's ordered selection, from lowest to highest priority.
/// Reopen after changing the installation or selection.
#[derive(Clone, Debug, Default)]
pub struct GraphicsPacks(Vec<PathBuf>);

impl GraphicsPacks {
    /// Select installed packs under `graphics/packs`. An empty selection
    /// does not touch the filesystem.
    ///
    /// # Errors
    /// Missing, linked, ambiguous or duplicate selections are refused.
    pub fn open(installation: &Path, ids: &[String]) -> io::Result<Self> {
        directories(&installation.join("graphics"), ids, "graphics").map(Self)
    }

    /// Select packs at startup only when the installation can supply the originals.
    ///
    /// # Errors
    /// Returns selection errors or refuses an unresolved managed installation.
    pub fn for_launch(installation: &Path, ids: &[String]) -> io::Result<Self> {
        // A switched installation may contain a different pack's geometry.
        // A backup folder alone cannot identify the verified original files.
        if !ids.is_empty() {
            match fs::symlink_metadata(installation.join(".eq-launcher-graphics")) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
                Ok(_) => {
                    return Err(invalid(
                        "graphics packs require an installation without launcher-managed texture switches",
                    ));
                }
            }
        }
        Self::open(installation, ids)
    }

    /// Open one original archive's texture sources once per load. A pack may
    /// contain an S3D or a directory named after the S3D or EQG archive.
    ///
    /// # Errors
    /// Invalid names, ambiguous paths and unreadable overlays fail the load.
    pub fn archive(&self, filename: &str) -> io::Result<ArchiveTextures> {
        let flip_dds = match extension(filename).as_str() {
            "s3d" => true,
            "eqg" => false,
            _ => return Err(invalid("expected an S3D or EQG filename")),
        };
        component(filename)?;
        let mut sources = Vec::new();
        for folder in self.0.iter().rev() {
            let Some(path) = child(folder, filename)? else {
                continue;
            };
            let info = metadata(&path)?;
            let content = if info.is_dir() {
                Content::Directory
            } else if flip_dds && info.is_file() {
                Content::open(&path).map_err(|e| at(&path, &e))?
            } else {
                return Err(at(&path, &invalid("expected a texture directory or S3D")));
            };
            sources.push((path, content));
        }
        Ok(ArchiveTextures { sources, flip_dds })
    }

    /// Resolve a loose texture by its original relative path, with stored row order.
    /// A missing override leaves the installed texture in charge.
    ///
    /// # Errors
    /// Invalid paths, ambiguous entries and unreadable replacements fail the load.
    pub fn loose_texture(&self, name: &str) -> io::Result<Option<ZoneTexture>> {
        texture_name(name)?;
        for folder in self.0.iter().rev() {
            if let Some(bytes) = loose(folder, name).map_err(|e| at(folder, &e))? {
                return decode(folder, name, &bytes, false).map(Some);
            }
        }
        Ok(None)
    }
}

/// Local to a single load. Entries are offsets into that load's texture vector.
#[derive(Default)]
pub(super) struct TextureIndex {
    pub(super) entries: std::collections::HashMap<String, usize>,
    overrides: Option<ArchiveTextures>,
}

impl std::fmt::Debug for TextureIndex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextureIndex")
            .field("entries", &self.entries.len())
            .field("has_overrides", &self.overrides.is_some())
            .finish()
    }
}

impl GraphicsPacks {
    pub(super) fn selected(&self) -> bool {
        !self.0.is_empty()
    }

    pub(super) fn index(&self, name: &str) -> Result<TextureIndex, crate::LoadError> {
        if !self.selected() {
            return Ok(TextureIndex::default());
        }
        Ok(TextureIndex {
            entries: std::collections::HashMap::new(),
            overrides: Some(self.archive(name).map_err(crate::LoadError::GraphicsPack)?),
        })
    }
}

impl TextureIndex {
    pub(super) fn replacement(
        &mut self,
        name: &str,
    ) -> Result<Option<ZoneTexture>, crate::LoadError> {
        match &mut self.overrides {
            // Stock material names are archive keys. Only portable image
            // names can also be override keys. Leave the rest to the archive.
            Some(source) if texture_name(name).is_ok() => {
                source.lookup(name).map_err(crate::LoadError::GraphicsPack)
            }
            _ => Ok(None),
        }
    }
}

/// An archive-specific view. Only image requests can be resolved.
pub struct ArchiveTextures {
    sources: Vec<(PathBuf, Content)>,
    flip_dds: bool,
}

impl ArchiveTextures {
    /// Return the highest-priority replacement for this exact member, if any.
    /// WLD and EQG retain their respective DDS orientations.
    ///
    /// # Errors
    /// Rejects invalid paths and bad replacements, without quietly falling
    /// through to a lower-priority pack.
    pub fn texture(&mut self, name: &str) -> io::Result<Option<ZoneTexture>> {
        texture_name(name)?;
        self.lookup(name)
    }

    fn lookup(&mut self, name: &str) -> io::Result<Option<ZoneTexture>> {
        for (path, source) in &mut self.sources {
            if let Some(bytes) = source.read(path, name).map_err(|e| at(path, &e))? {
                return decode(path, name, &bytes, self.flip_dds).map(Some);
            }
        }
        Ok(None)
    }
}

enum Content {
    Directory,
    Packed {
        reader: PfsReader<File>,
        names: BTreeMap<String, String>,
    },
}

impl Content {
    fn open(path: &Path) -> io::Result<Self> {
        let mut reader = PfsReader::open(File::open(path)?).map_err(io::Error::other)?;
        let mut names = BTreeMap::new();
        // The archive lookup uses a filename checksum. Require the complete
        // directory key as well, so a missing member cannot match by checksum.
        for name in reader.filenames().map_err(io::Error::other)? {
            if !image_name(&name) {
                continue;
            }
            texture_name(&name)?;
            if names.insert(name.to_ascii_lowercase(), name).is_some() {
                return Err(invalid("ambiguous texture member"));
            }
        }
        Ok(Self::Packed { reader, names })
    }

    fn read(&mut self, path: &Path, name: &str) -> io::Result<Option<Vec<u8>>> {
        match self {
            Self::Directory => loose(path, name),
            Self::Packed { reader, names } => {
                let Some(original) = names.get(&name.to_ascii_lowercase()) else {
                    return Ok(None);
                };
                reader
                    .get(original)
                    .map_err(io::Error::other)?
                    .map(Some)
                    .ok_or_else(|| invalid("listed texture missing from archive"))
            }
        }
    }
}

fn decode(path: &Path, name: &str, bytes: &[u8], flip_dds: bool) -> io::Result<ZoneTexture> {
    if !(bytes.starts_with(b"BM")
        || crate::dds::is_dds(bytes)
        || bytes.starts_with(b"\x89PNG\r\n\x1a\n"))
    {
        return Err(at(
            path,
            &invalid(&format!("unsupported texture data for {name}")),
        ));
    }
    decode_texture(name, bytes, flip_dds)
        .map_err(|e| at(path, &io::Error::new(io::ErrorKind::InvalidData, e)))
}

fn at(path: &Path, error: &io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{}: {error}", path.display()))
}

fn extension(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default()
}

fn image_name(name: &str) -> bool {
    matches!(extension(name).as_str(), "bmp" | "dds" | "png")
}

fn component(part: &str) -> io::Result<()> {
    if part.is_empty()
        || part.len() > 255
        || part.ends_with(['.', ' '])
        || reserved(part)
        || !part.bytes().all(|b| b.is_ascii_graphic() || b == b' ')
        || part.contains(['/', '\\', ':', '?', '*', '"', '<', '>', '|'])
    {
        return Err(invalid("invalid texture path component"));
    }
    Ok(())
}

fn texture_name(name: &str) -> io::Result<()> {
    if !image_name(name) {
        return Err(invalid("expected a BMP, DDS or PNG texture"));
    }
    for part in name.split('/') {
        component(part)?;
        if matches!(extension(part).as_str(), "s3d" | "eqg") {
            return Err(invalid(
                "use the archive texture reader for archive members",
            ));
        }
        if part.eq_ignore_ascii_case("uifiles") {
            return Err(invalid("UI art is not a graphics replacement"));
        }
    }
    Ok(())
}

fn loose(root: &Path, name: &str) -> io::Result<Option<Vec<u8>>> {
    let mut path = root.to_owned();
    for part in name.split('/') {
        let Some(next) = child(&path, part)? else {
            return Ok(None);
        };
        path = next;
    }
    if !metadata(&path)?.is_file() {
        return Err(invalid("expected a regular texture file"));
    }
    fs::read(path).map(Some)
}

fn child(root: &Path, name: &str) -> io::Result<Option<PathBuf>> {
    directory(root)?;
    let mut found = None;
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        if entry.file_name().eq_ignore_ascii_case(name) && found.replace(entry.path()).is_some() {
            return Err(invalid("ambiguous graphics path"));
        }
    }
    Ok(found)
}

#[cfg(test)]
pub(crate) mod tests;
