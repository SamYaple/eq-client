//! Read-only sources for an ordered selection of installed map packs.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
};

/// An installed map file, kept separate from the player's writable layers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapSource {
    /// The selected directory name, or None for conventional fallback files.
    pub pack: Option<String>,
    /// Positive decimal suffix without leading zeroes, or None for the base.
    /// Keep the digits even when the number does not fit in a machine word.
    pub number: Option<String>,
    /// File contents decoded with the same byte mapping as [`super::ZoneMap`].
    pub text: String,
}

/// Reads one zone from a nonempty selection in draw order, base first and
/// then in numeric order within each pack. Only if no pack supplies the zone
/// are files read from the conventional maps folder. Player edits are separate.
/// Without a pack selection use [`super::ZoneMap::load`] as usual.
///
/// # Errors
/// Invalid or duplicate IDs, missing packs, ambiguous names, linked paths
/// and unreadable selected files fail the load instead of changing sources.
pub fn read_pack_layers(
    installation: &Path,
    zone: &str,
    ids: &[&str],
) -> io::Result<Vec<MapSource>> {
    let zone = crate::zone_name(zone)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
    let mut selected = BTreeSet::new();
    if ids.is_empty() {
        return Err(invalid("no map packs selected"));
    }
    for id in ids {
        if !valid_id(id) || !selected.insert(id.to_ascii_lowercase()) {
            return Err(invalid("invalid or duplicate map pack ID"));
        }
    }
    let maps = installation.join("maps");
    directory(&maps)?;
    let packs = maps.join("packs");
    directory(&packs)?;
    let mut found = BTreeMap::new();
    for entry in fs::read_dir(&packs)? {
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let key = name.to_ascii_lowercase();
        if selected.contains(&key) && found.insert(key, name).is_some() {
            return Err(invalid("ambiguous map pack directory"));
        }
    }
    let mut layers = Vec::new();
    for id in ids {
        let name = found
            .get(&id.to_ascii_lowercase())
            .filter(|name| name.as_str() == *id)
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotFound, format!("missing map pack {id}"))
            })?;
        let folder = packs.join(name);
        directory(&folder)?;
        read_folder(&folder, zone, Some(name), &mut layers)?;
    }
    if layers.is_empty() {
        read_folder(&maps, zone, None, &mut layers)?;
    }
    Ok(layers)
}

fn invalid(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, reason)
}

fn valid_id(id: &str) -> bool {
    if id.len() > 255
        || !id.starts_with(|c: char| c.is_ascii_alphanumeric())
        || id.ends_with('.')
        || !id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
    {
        return false;
    }
    let stem = id
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    !matches!(stem.as_str(), "con" | "aux" | "nul" | "prn")
        && !matches!(
            stem.as_bytes(),
            [b'c', b'o', b'm', b'0'..=b'9'] | [b'l', b'p', b't', b'0'..=b'9']
        )
}

fn metadata(path: &Path) -> io::Result<fs::Metadata> {
    let info = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        if info.file_attributes() & 0x400 != 0 {
            return Err(invalid("linked map path"));
        }
    }
    Ok(info)
}

fn directory(path: &Path) -> io::Result<()> {
    if !metadata(path)?.is_dir() {
        return Err(invalid("expected a map directory"));
    }
    Ok(())
}

fn read_folder(
    folder: &Path,
    zone: &str,
    pack: Option<&str>,
    out: &mut Vec<MapSource>,
) -> io::Result<()> {
    let mut files = BTreeMap::<(usize, String), PathBuf>::new();
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        let Some(number) = super::layer_digits(&path, zone) else {
            continue;
        };
        let key = (number.len(), number.to_owned());
        if files.insert(key, path).is_some() {
            return Err(invalid("ambiguous map layer"));
        }
    }
    for ((_, number), path) in files {
        if !metadata(&path)?.is_file() {
            return Err(invalid("expected an ordinary map file"));
        }
        out.push(MapSource {
            pack: pack.map(str::to_owned),
            number: (!number.is_empty()).then_some(number),
            text: super::latin1(&fs::read(path)?),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests;
