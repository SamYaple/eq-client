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
    if ids.is_empty() {
        return Err(invalid("no map packs selected"));
    }
    let selection = ids.iter().map(|&id| id.to_owned()).collect::<Vec<_>>();
    Ok(sources(installation, zone, &selection)?.files)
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

pub(super) fn metadata(path: &Path) -> io::Result<fs::Metadata> {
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

pub(super) fn directory(path: &Path) -> io::Result<()> {
    if !metadata(path)?.is_dir() {
        return Err(invalid("expected a map directory"));
    }
    Ok(())
}

/// Validate a launcher's ordered selection against this installation.
/// An empty list uses conventional maps and requires no packs folder.
///
/// # Errors
/// A selected pack is missing, ambiguous, linked or has an invalid ID.
pub fn validate_map_packs(installation: &Path, ids: &[String]) -> io::Result<()> {
    directories(&installation.join("maps"), ids).map(drop)
}

fn directories(maps: &Path, ids: &[String]) -> io::Result<Vec<PathBuf>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut selected = BTreeSet::new();
    for id in ids {
        if !valid_id(id) || !selected.insert(id.to_ascii_lowercase()) {
            return Err(invalid("invalid or duplicate map pack ID"));
        }
    }
    directory(maps)?;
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
    ids.iter()
        .map(|id| {
            if found.get(&id.to_ascii_lowercase()) != Some(id) {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("missing map pack {id}"),
                ));
            }
            let folder = packs.join(id);
            directory(&folder)?;
            Ok(folder)
        })
        .collect()
}

#[derive(Default)]
pub(super) struct Sources {
    pub files: Vec<MapSource>,
    pub unreadable: [bool; 4],
}

pub(super) fn sources(installation: &Path, zone: &str, ids: &[String]) -> io::Result<Sources> {
    let maps = installation.join("maps");
    let mut result = Sources::default();
    for (id, folder) in ids.iter().zip(directories(&maps, ids)?) {
        result.read_folder(&folder, zone, Some(id), true)?;
    }
    if result.files.is_empty() {
        result.read_folder(&maps, zone, None, !ids.is_empty())?;
    }
    Ok(result)
}

// Conventional base and toolbar files have canonical paths, even if a
// directory listing is unavailable. Keep their individual read failures.
fn paths(folder: &Path, zone: &str, strict: bool) -> io::Result<Vec<(String, PathBuf)>> {
    let mut files = BTreeMap::new();
    if !strict {
        files.insert((0, String::new()), Some(folder.join(format!("{zone}.txt"))));
        for layer in 1..=3 {
            files.insert(
                (1, layer.to_string()),
                Some(folder.join(format!("{zone}_{layer}.txt"))),
            );
        }
    }
    let entries = match fs::read_dir(folder) {
        Ok(entries) => Some(entries),
        Err(e) if strict => return Err(e),
        Err(_) => None,
    };
    for entry in entries.into_iter().flatten() {
        let entry = match entry {
            Ok(entry) => entry,
            Err(e) if strict => return Err(e),
            Err(_) => continue,
        };
        let path = entry.path();
        let Some(number) = super::layer_digits(&path, zone) else {
            continue;
        };
        if !strict
            && (!number.parse::<u32>().is_ok_and(|n| n > 3)
                || !entry.file_type().is_ok_and(|kind| kind.is_file()))
        {
            continue;
        }
        let key = (number.len(), number.to_owned());
        if let Some(slot) = files.get_mut(&key) {
            if strict {
                return Err(invalid("ambiguous map layer"));
            }
            *slot = None;
        } else {
            files.insert(key, Some(path));
        }
    }
    Ok(files
        .into_iter()
        .filter_map(|((_, number), path)| Some((number, path?)))
        .collect())
}

impl Sources {
    fn read_folder(
        &mut self,
        folder: &Path,
        zone: &str,
        pack: Option<&str>,
        strict: bool,
    ) -> io::Result<()> {
        for (number, path) in paths(folder, zone, strict)? {
            if strict && !metadata(&path)?.is_file() {
                return Err(invalid("expected an ordinary map file"));
            }
            match fs::read(path) {
                Ok(bytes) => self.files.push(MapSource {
                    pack: pack.map(str::to_owned),
                    number: (!number.is_empty()).then_some(number),
                    text: super::latin1(&bytes),
                }),
                Err(e) if strict => return Err(e),
                Err(e) if e.kind() != io::ErrorKind::NotFound => {
                    if let Some(flag) = self
                        .unreadable
                        .get_mut(number.parse::<usize>().unwrap_or(0))
                    {
                        *flag = true;
                    }
                }
                Err(_) => {}
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
