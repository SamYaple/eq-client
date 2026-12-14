//! Shared ordinary archive selection. Other EQGs remain explicit-reader inputs.
use std::path::{Path, PathBuf};

use crate::archives::Format;
use crate::{LoadError, zone_name};

/// The archive selected for all ordinary views of a zone.
///
/// Selection is not validation: a present archive may still be unsupported or
/// malformed when read. An EQG is read through a bounded EQGZ1 geometry and
/// region profile; a zone with a classic archive keeps it.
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

    /// Whether the bounded EQG reader must consume this archive.
    #[must_use]
    pub fn is_eqg(&self) -> bool {
        self.eqg
    }

    /// Whether prebuild must verify its current geometry key: the zone has
    /// an EQG installed, chosen or not, so its source can differ between
    /// runs. A cache count based only on settings cannot distinguish those
    /// sources.
    #[must_use]
    pub fn requires_geometry_key(&self) -> bool {
        self.changing_format
    }
}

/// Selects the ordinary scene, collision and region archive without decoding it.
///
/// The choice is made from the installed files alone, the same way for every
/// zone: the classic archive when installed, else the EQG. An unreadable or
/// unsupported selected EQG never silently loads a different world. This
/// conservative policy does not reproduce the original program's aggregate
/// success after partial archive failures.
///
/// # Errors
/// Returns [`LoadError`] for unsafe names or an inaccessible selected EQG.
pub fn zone_source(directory: &Path, name: &str) -> Result<ZoneSource, LoadError> {
    let name = zone_name(name)?;
    let file = crate::archives::zone_file(directory, name)
        .map_err(|(path, source)| LoadError::OpenArchive { path, source })?;
    Ok(ZoneSource {
        path: file.path,
        eqg: file.format == Format::Eqg,
        changing_format: file.has_eqg,
    })
}
