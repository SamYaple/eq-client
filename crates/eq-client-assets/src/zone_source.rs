//! Shared ordinary archive selection. Other EQGs remain explicit-reader inputs.
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use crate::{LoadError, zone_name};

/// The archive selected for all ordinary views of a zone.
///
/// Selection is not validation: a present archive may still be unsupported or
/// malformed when read. Bazaar has a bounded EQGZ1 geometry/region profile;
/// other zones retain their classic archive path.
#[derive(Debug)]
pub struct ZoneSource {
    path: PathBuf,
    eqg: bool,
    changing_format: bool,
}

impl ZoneSource {
    /// The selected archive, including the classic path when no archive exists.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether the bounded Bazaar EQG reader must consume this archive.
    #[must_use]
    pub fn is_eqg(&self) -> bool {
        self.eqg
    }

    /// Whether prebuild must verify its current geometry key, including when
    /// this zone switches back to classic after removing its EQG. A cache
    /// count based only on settings cannot distinguish those sources.
    #[must_use]
    pub fn requires_geometry_key(&self) -> bool {
        self.changing_format
    }
}

/// Selects the ordinary scene, collision and region archive without decoding it.
///
/// A Bazaar EQG takes precedence when present. Only its absence falls through
/// to S3D; unreadable or unsupported selected EQGs never silently load a
/// different world. This conservative policy does not reproduce the original
/// program's aggregate success after partial archive failures.
///
/// # Errors
/// Returns [`LoadError`] for unsafe names or an inaccessible eligible EQG.
pub fn zone_source(directory: &Path, name: &str) -> Result<ZoneSource, LoadError> {
    let name = zone_name(name)?;
    let changing_format = name == "bazaar";
    if changing_format {
        let path = directory.join(format!("{name}.eqg"));
        match File::open(&path) {
            Ok(_) => {
                return Ok(ZoneSource {
                    path,
                    eqg: true,
                    changing_format,
                });
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(source) => return Err(LoadError::OpenArchive { path, source }),
        }
    }
    Ok(ZoneSource {
        path: crate::archives::path(directory, crate::archives::zone(name)),
        eqg: false,
        changing_format,
    })
}
