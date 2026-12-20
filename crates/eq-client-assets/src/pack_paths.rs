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

pub(crate) fn reserved(name: &str) -> bool {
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
    let mut found = BTreeMap::new();
    for entry in fs::read_dir(&packs)? {
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let key = name.to_ascii_lowercase();
        if selected.contains(&key) && found.insert(key, name).is_some() {
            return Err(invalid(&format!("ambiguous {kind} pack directory")));
        }
    }
    ids.iter()
        .map(|id| {
            if found.get(&id.to_ascii_lowercase()) != Some(id) {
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
