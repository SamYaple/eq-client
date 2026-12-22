//! Directory identity and link checks for read-only installed packs.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
};

pub(crate) fn invalid(reason: &str) -> io::Error {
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
    !reserved(id)
}

/// Whether Windows takes a file name for a device, such as `NUL` or
/// `com1.txt`, whatever folder it is in.
#[must_use]
pub fn reserved(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_lowercase();
    matches!(stem.as_str(), "con" | "aux" | "nul" | "prn")
        || matches!(
            stem.as_bytes(),
            [b'c', b'o', b'm', b'0'..=b'9'] | [b'l', b'p', b't', b'0'..=b'9']
        )
}

pub(crate) fn metadata(path: &Path) -> io::Result<fs::Metadata> {
    let info = fs::symlink_metadata(path)?;
    if info.is_symlink() {
        return Err(invalid("linked path"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        if info.file_attributes() & 0x400 != 0 {
            return Err(invalid("linked path"));
        }
    }
    Ok(info)
}

pub(crate) fn directory(path: &Path) -> io::Result<()> {
    if !metadata(path)?.is_dir() {
        return Err(invalid("expected a directory"));
    }
    Ok(())
}

pub(crate) fn directories(root: &Path, ids: &[String], kind: &str) -> io::Result<Vec<PathBuf>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut selected = BTreeSet::new();
    for id in ids {
        if !valid_id(id) || !selected.insert(id.to_ascii_lowercase()) {
            return Err(invalid(&format!("invalid or duplicate {kind} pack ID")));
        }
    }
    directory(root)?;
    let packs = root.join("packs");
    directory(&packs)?;
    let found = names(&packs, |key| selected.contains(key))?;
    ids.iter()
        .map(|id| {
            let name = found.get(&id.to_ascii_lowercase());
            if matches!(name, Some(None)) {
                return Err(invalid(&format!("ambiguous {kind} pack directory")));
            }
            if name.and_then(Option::as_ref) != Some(id) {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("missing {kind} pack {id}"),
                ));
            }
            let folder = packs.join(id);
            directory(&folder)?;
            Ok(folder)
        })
        .collect()
}

// A duplicate key stays ambiguous even if there are three or more variants.
fn names(
    packs: &Path,
    include: impl Fn(&str) -> bool,
) -> io::Result<BTreeMap<String, Option<String>>> {
    let mut found = BTreeMap::new();
    for entry in fs::read_dir(packs)? {
        let Ok(name) = entry?.file_name().into_string() else {
            continue;
        };
        let key = name.to_ascii_lowercase();
        if include(&key) && valid_id(&name) {
            found
                .entry(key)
                .and_modify(|entry| *entry = None)
                .or_insert(Some(name));
        }
    }
    Ok(found)
}

/// The two independent installed pack directories. UI skins live elsewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackKind {
    /// Zone map files under maps/packs.
    Maps,
    /// Texture replacements under graphics/packs.
    Graphics,
}

impl PackKind {
    /// List selectable directory IDs without opening assets or choosing an order.
    /// Preserve exact names, sorted by their ASCII case-insensitive key.
    ///
    /// # Errors
    /// The directory exists but cannot be listed safely.
    pub fn installed(self, installation: &Path) -> io::Result<Vec<String>> {
        let root = installation.join(match self {
            Self::Maps => "maps",
            Self::Graphics => "graphics",
        });
        let packs = root.join("packs");
        match directory(&root).and_then(|()| directory(&packs)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            result => result?,
        }
        Ok(names(&packs, |_| true)?
            .into_values()
            .flatten()
            .filter(|id| directory(&packs.join(id)).is_ok())
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphics_packs::{GraphicsPacks, tests::Installation};

    #[test]
    fn installed_choices_are_separate_and_use_the_readers_directory_rules() {
        let root = Installation::new();
        for kind in [PackKind::Maps, PackKind::Graphics] {
            assert_eq!(kind.installed(&root.0).unwrap(), Vec::<String>::new());
        }
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 0);
        for folder in [
            "maps/packs/Atlas",
            "graphics/packs/Atlas",
            "graphics/packs/alpha.2",
            "graphics/packs/-unsafe",
            "graphics/packs/not a pack",
            "uifiles/Other",
        ] {
            fs::create_dir_all(root.0.join(folder)).unwrap();
        }
        fs::write(root.0.join("graphics/packs/file"), b"").unwrap();
        let graphics = PackKind::Graphics.installed(&root.0).unwrap();
        let maps = PackKind::Maps.installed(&root.0).unwrap();
        assert_eq!(graphics, ["alpha.2", "Atlas"]);
        assert_eq!(maps, ["Atlas"]);
        GraphicsPacks::open(&root.0, &graphics).unwrap();
        crate::maps::validate_map_packs(&root.0, &maps).unwrap();
        fs::remove_dir(root.0.join("graphics/packs/Atlas")).unwrap();
        assert_eq!(PackKind::Graphics.installed(&root.0).unwrap(), ["alpha.2"]);
        assert_eq!(PackKind::Maps.installed(&root.0).unwrap(), maps);
    }

    #[test]
    fn case_collisions_do_not_elect_a_winner_or_hide_unrelated_choices() {
        let root = Installation::new();
        let packs = root.0.join("maps/packs");
        for name in ["Alpha", "ALPHA", "alpha", "Beta"] {
            fs::create_dir_all(packs.join(name)).unwrap();
        }
        let choices = PackKind::Maps.installed(&root.0).unwrap();
        // Case-insensitive filesystems create a single Alpha directory.
        if fs::read_dir(&packs).unwrap().count() == 2 {
            assert_eq!(choices, ["Alpha", "Beta"]);
        } else {
            assert_eq!(choices, ["Beta"]);
            assert!(crate::maps::validate_map_packs(&root.0, &["Alpha".to_owned()]).is_err());
        }
    }
}
