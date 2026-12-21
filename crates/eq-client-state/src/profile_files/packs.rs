//! Ordered pack choices are local to an installation, before a character is selected.
use super::{Store, write};
use eq_client_assets::pack_paths::PackKind;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::{Path, PathBuf},
};

mod selection;
pub use selection::Selection;

const FILE: &str = "packs.json";
const LIMIT: usize = 1024 * 1024;
type Orders = BTreeMap<PathBuf, BTreeMap<String, Vec<String>>>;

fn key(kind: PackKind) -> &'static str {
    match kind {
        PackKind::Maps => "maps",
        PackKind::Graphics => "graphics",
    }
}

fn read(settings: &Path) -> io::Result<Orders> {
    let store = Store {
        directory: Some(settings.to_owned()),
        ..Store::default()
    };
    match store.read_bounded(FILE, LIMIT)? {
        None => Ok(Orders::new()),
        Some(text) => Ok(serde_json::from_str(&text)?),
    }
}

/// Read the saved order, including packs that are currently unavailable.
///
/// # Errors
/// Returns an error for an unreadable settings file or installation.
pub fn saved(settings: &Path, root: &Path, kind: PackKind) -> io::Result<Vec<String>> {
    Ok(read(settings)?
        .remove(&root.canonicalize()?)
        .and_then(|mut orders| orders.remove(key(kind)))
        .unwrap_or_default())
}

/// Use the last saved selection only if no explicit order was supplied.
/// Ignore missing packs without modifying the saved list.
///
/// # Errors
/// An unreadable list leaves the caller's selection unchanged.
pub fn restore(
    settings: &Path,
    root: &Path,
    kind: PackKind,
    ids: &mut Vec<String>,
) -> io::Result<()> {
    if !ids.is_empty() {
        return Ok(());
    }
    let wanted = saved(settings, root, kind)?;
    if !wanted.is_empty() {
        let mut available = kind.installed(root)?.into_iter().collect::<BTreeSet<_>>();
        ids.extend(wanted.into_iter().filter(|id| available.remove(id)));
    }
    Ok(())
}

/// Replace one explicitly edited selection, preserving other pack kinds and installations.
///
/// # Errors
/// Rejects unavailable or duplicate IDs, unreadable settings or a failed atomic write.
pub fn save(settings: &Path, root: &Path, kind: PackKind, ids: &[String]) -> io::Result<()> {
    if !ids.is_empty() {
        let mut available = kind.installed(root)?.into_iter().collect::<BTreeSet<_>>();
        if !ids.iter().all(|id| available.remove(id)) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Missing or duplicate pack",
            ));
        }
    }
    let mut orders = read(settings)?;
    let directory = root.canonicalize()?;
    if ids.is_empty() {
        if let Some(entry) = orders.get_mut(&directory) {
            entry.remove(key(kind));
            if entry.is_empty() {
                orders.remove(&directory);
            }
        }
    } else {
        orders
            .entry(directory)
            .or_default()
            .insert(key(kind).into(), ids.to_vec());
    }
    let text = serde_json::to_string_pretty(&orders)?;
    if text.len() > LIMIT {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Pack settings exceed the size limit",
        ));
    }
    write(settings, &settings.join(FILE), &text, Some(LIMIT as u64))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile_files::Scratch;
    use PackKind::{Graphics, Maps};
    use std::fs;

    fn restored(settings: &Path, root: &Path, kind: PackKind) -> Vec<String> {
        let mut ids = Vec::new();
        restore(settings, root, kind, &mut ids).unwrap();
        ids
    }

    #[test]
    fn installed_folders_alone_never_select_packs_and_choices_stay_with_the_install() {
        let settings = Scratch::new();
        let first = Scratch::new();
        let second = Scratch::new();
        for root in [&first.0, &second.0] {
            for folder in ["maps/packs/One", "graphics/packs/One", "graphics/packs/Two"] {
                fs::create_dir_all(root.join(folder)).unwrap();
            }
            assert_eq!(restored(&settings.0, root, Graphics), Vec::<String>::new());
        }
        assert!(!settings.0.join(FILE).exists());
        save(
            &settings.0,
            &first.0,
            Graphics,
            &["Two".into(), "One".into()],
        )
        .unwrap();
        save(&settings.0, &first.0, Maps, &["One".into()]).unwrap();
        save(&settings.0, &second.0, Graphics, &["One".into()]).unwrap();
        assert_eq!(
            restored(&settings.0, &first.0.join("."), Graphics),
            ["Two", "One"]
        );
        assert_eq!(restored(&settings.0, &second.0, Graphics), ["One"]);
        assert_eq!(restored(&settings.0, &second.0, Maps), Vec::<String>::new());
        save(&settings.0, &first.0, Graphics, &[]).unwrap();
        assert_eq!(
            restored(&settings.0, &first.0, Graphics),
            Vec::<String>::new()
        );
        assert_eq!(restored(&settings.0, &first.0, Maps), ["One"]);
        assert_eq!(restored(&settings.0, &second.0, Graphics), ["One"]);
    }

    #[test]
    fn explicit_override_and_missing_or_invalid_folders_do_not_rewrite_the_order() {
        let settings = Scratch::new();
        let root = Scratch::new();
        for name in ["A", "B", "C"] {
            fs::create_dir_all(root.0.join("maps/packs").join(name)).unwrap();
        }
        let file = settings.0.join(FILE);
        save(&settings.0, &root.0, Maps, &["B".into(), "A".into()]).unwrap();
        let before = fs::read(&file).unwrap();
        let mut explicit = vec!["C".into()];
        restore(&settings.0, &root.0, Maps, &mut explicit).unwrap();
        assert_eq!(explicit, ["C"]);
        fs::remove_dir(root.0.join("maps/packs/B")).unwrap();
        assert_eq!(restored(&settings.0, &root.0, Maps), ["A"]);
        assert_eq!(saved(&settings.0, &root.0, Maps).unwrap(), ["B", "A"]);
        for ids in [
            vec!["A".into(), "A".into()],
            vec!["..".into()],
            vec!["B".into()],
        ] {
            assert!(save(&settings.0, &root.0, Maps, &ids).is_err());
        }
        fs::create_dir(root.0.join("maps/packs/B")).unwrap();
        assert_eq!(restored(&settings.0, &root.0, Maps), ["B", "A"]);
        assert_eq!(fs::read(&file).unwrap(), before);
    }

    #[test]
    fn malformed_settings_do_not_erase_other_installations() {
        let settings = Scratch::new();
        let root = Scratch::new();
        let file = settings.0.join(FILE);
        fs::write(&file, b"{").unwrap();
        let mut explicit = vec!["manual".into()];
        restore(&settings.0, &root.0, Maps, &mut explicit).unwrap();
        assert_eq!(explicit, ["manual"]);
        assert!(restore(&settings.0, &root.0, Maps, &mut Vec::new()).is_err());
        assert!(save(&settings.0, &root.0, Maps, &[]).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"{");
    }
}
