//! Shared ordinary archive selection. Other EQGs remain explicit-reader inputs.
use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{self, AtomicBool};

use crate::archives::Format;
use crate::{LoadError, zone_name};

/// Which of a zone's two archives its views read where the installation has
/// both. A zone installed one way is that zone under either layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ZoneLayout {
    /// The classic S3D archive.
    #[default]
    Classic,
    /// The EQG archive later expansions brought, as the original program
    /// prefers.
    Revamped,
}

/// The layout of the zone on screen, shared with the session's own reads of
/// the same zone. The scene sets it as it starts loading a zone, so a choice
/// made meanwhile waits for the next one.
#[derive(Clone, Debug, Default)]
pub struct LayoutInForce(Arc<AtomicBool>);

/// Two handles are equal when they give the same layout.
impl PartialEq for LayoutInForce {
    fn eq(&self, other: &Self) -> bool {
        self.get() == other.get()
    }
}

impl ZoneLayout {
    /// The name a zone's walking map is kept under: its two versions have one
    /// each, so neither build throws the other's away.
    #[must_use]
    pub fn map_name(self, zone: &str) -> String {
        match self {
            Self::Classic => zone.to_owned(),
            Self::Revamped => format!("{zone}_eqg"),
        }
    }
}

impl LayoutInForce {
    /// The layout the zone on screen was loaded in.
    #[must_use]
    pub fn get(&self) -> ZoneLayout {
        if self.0.load(atomic::Ordering::Acquire) {
            ZoneLayout::Revamped
        } else {
            ZoneLayout::Classic
        }
    }

    /// Notes the layout a zone is about to be loaded in.
    pub fn set(&self, layout: ZoneLayout) {
        self.0
            .store(layout == ZoneLayout::Revamped, atomic::Ordering::Release);
    }
}

/// The archive selected for all ordinary views of a zone.
///
/// Selection is not validation: a present archive may still be unsupported or
/// malformed when read. An EQG is read through a bounded EQGZ1 geometry and
/// region profile.
#[derive(Debug)]
pub struct ZoneSource {
    path: PathBuf,
    eqg: bool,
    changing_format: bool,
    revamped: bool,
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

    /// Which of its two archives this is, for a zone installed both ways; the
    /// default for any other.
    #[must_use]
    pub fn layout(&self) -> ZoneLayout {
        if self.revamped {
            ZoneLayout::Revamped
        } else {
            ZoneLayout::Classic
        }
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
/// The choice is made from the installed files and the layout alone, the same
/// way for every zone: the layout's archive when installed, else the other.
/// An unreadable or
/// unsupported selected EQG never silently loads a different world. This
/// conservative policy does not reproduce the original program's aggregate
/// success after partial archive failures.
///
/// # Errors
/// Returns [`LoadError`] for unsafe names or an inaccessible selected EQG.
pub fn zone_source(
    directory: &Path,
    name: &str,
    layout: ZoneLayout,
) -> Result<ZoneSource, LoadError> {
    let name = zone_name(name)?;
    let file = crate::archives::zone_file(directory, name, layout)
        .map_err(|(path, source)| LoadError::OpenArchive { path, source })?;
    Ok(ZoneSource {
        path: file.path,
        eqg: file.format == Format::Eqg,
        changing_format: file.has_eqg,
        revamped: file.revamped,
    })
}

/// What [`layout_on_server`] chose, and from which numbers.
#[derive(Debug)]
pub struct LayoutChoice {
    /// The layout to load.
    pub layout: ZoneLayout,
    /// The numbers it compared, for a zone whose version they can tell.
    pub compared: Option<ComparedLines>,
}

/// The zone lines' numbers of a zone's two versions and of the server.
#[derive(Debug)]
pub struct ComparedLines {
    /// The server's list, or none when it never came.
    pub listed: Option<Vec<u32>>,
    /// The classic zone's own; empty too when that archive can't be read.
    pub classic: BTreeSet<u32>,
    /// The EQG's own.
    pub revamped: BTreeSet<u32>,
}

/// The layout to load a zone in on a server whose numbered zone lines `listed`
/// gives (none when it never says). `asked` is the player's own choice.
///
/// No server says which version of a zone it runs, but each lists the numbers
/// of that version's zone lines before the zone is shown, and the two versions
/// number theirs apart: Lavastorm's EQG has 10 to 60, and a server running the
/// classic zone lists 1, 2, 25 and so on. In the other version the player would
/// arrive under the floor or in lava, so the one with more of its lines listed
/// loads, whatever the player asked. The player's choice settles a tie, and a
/// zone whose EQG has no numbered lines. A server that lists none of the EQG's,
/// or nothing at all, gets the classic zone. A classic zone may have none of
/// its own, as the Nektulos that names its destinations itself, and then one
/// listed line of the EQG's is enough.
///
/// Only a zone installed both ways asks for the list.
pub fn layout_on_server(
    directory: &Path,
    name: &str,
    asked: ZoneLayout,
    listed: impl FnOnce() -> Option<Vec<u32>>,
) -> LayoutChoice {
    // A file that can't be read keeps the choice, so its load says why.
    let revamped = zone_source(directory, name, ZoneLayout::Revamped)
        .ok()
        .filter(|source| source.layout() == ZoneLayout::Revamped)
        .and_then(|source| crate::eqg::zone_line_numbers(source.path(), name).ok())
        .filter(|numbers| !numbers.is_empty());
    let Some(revamped) = revamped else {
        return LayoutChoice {
            layout: asked,
            compared: None,
        };
    };
    let listed = listed();
    // Unreadable here, the classic zone says why if it is the one to load.
    let classic = crate::load_zone_regions(directory, name, ZoneLayout::Classic)
        .map(|regions| regions.zone_line_numbers())
        .unwrap_or_default();
    let count = |numbers: &BTreeSet<u32>| {
        let listed = listed.as_deref().unwrap_or_default();
        numbers.iter().filter(|n| listed.contains(n)).count()
    };
    let layout = match count(&revamped).cmp(&count(&classic)) {
        _ if count(&revamped) == 0 => ZoneLayout::Classic,
        Ordering::Greater => ZoneLayout::Revamped,
        Ordering::Equal => asked,
        Ordering::Less => ZoneLayout::Classic,
    };
    LayoutChoice {
        layout,
        compared: Some(ComparedLines {
            listed,
            classic,
            revamped,
        }),
    }
}
