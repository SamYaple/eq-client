//! An explicit draft of a single installation's pack preferences.
use super::{PackKind, Path, PathBuf, io, save, saved};

/// Editable preferences are independent of the packs in use by the running client.
#[derive(Debug)]
pub struct Selection {
    settings: PathBuf,
    root: PathBuf,
    kind: PackKind,
    installed: Vec<String>,
    wanted: Vec<String>,
}

impl Selection {
    /// Begin with the saved list, even if this run supplied a different order.
    ///
    /// # Errors
    /// Returns the settings or directory error instead of opening an empty draft.
    pub fn open(settings: &Path, root: &Path, kind: PackKind) -> io::Result<Self> {
        let root = root.canonicalize()?;
        Ok(Self {
            settings: settings.to_owned(),
            kind,
            wanted: saved(settings, &root, kind)?,
            installed: kind.installed(&root)?,
            root,
        })
    }

    /// Refresh the available folders without losing edits or enabling new packs.
    ///
    /// # Errors
    /// On failure the last successful listing remains intact.
    pub fn rescan(&mut self) -> io::Result<()> {
        self.installed = self.kind.installed(&self.root)?;
        Ok(())
    }

    /// Folders found by the last successful scan, including enabled packs.
    #[must_use]
    pub fn installed(&self) -> &[String] {
        &self.installed
    }

    /// Ordered from lowest to highest priority, including any missing or duplicate rows.
    #[must_use]
    pub fn wanted(&self) -> &[String] {
        &self.wanted
    }

    /// Enable an installed pack at the highest priority.
    pub fn enable(&mut self, id: &str) -> bool {
        if self.wanted.iter().any(|item| item == id)
            || !self.installed.iter().any(|item| item == id)
        {
            return false;
        }
        self.wanted.push(id.to_owned());
        true
    }

    /// Remove only the indicated occurrence, including a missing or duplicate pack.
    pub fn disable(&mut self, row: usize) -> bool {
        if row >= self.wanted.len() {
            return false;
        }
        self.wanted.remove(row);
        true
    }

    /// Change priority while preserving the relative order of the other packs.
    pub fn move_to(&mut self, row: usize, destination: usize) -> bool {
        let len = self.wanted.len();
        if row >= len || destination >= len || row == destination {
            return false;
        }
        let id = self.wanted.remove(row);
        self.wanted.insert(destination, id);
        true
    }

    /// Prepare to disable every pack of this kind.
    pub fn clear(&mut self) {
        self.wanted.clear();
    }

    /// Revalidate the entire draft against the installation before saving.
    ///
    /// # Errors
    /// If validation or writing fails, keep the draft available for correction.
    pub fn save(&self) -> io::Result<()> {
        save(&self.settings, &self.root, self.kind, &self.wanted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile_files::Scratch;
    use PackKind::{Graphics, Maps};
    use std::fs;

    #[test]
    fn rescanning_keeps_the_draft_and_only_explicit_save_changes_startup() {
        let settings = Scratch::new();
        let root = Scratch::new();
        let folders = root.0.join("graphics/packs");
        for name in ["A", "B", "C"] {
            fs::create_dir_all(folders.join(name)).unwrap();
        }
        let open = || Selection::open(&settings.0, &root.0, Graphics).unwrap();
        let mut draft = open();
        assert!(!draft.enable("a"));
        assert!(draft.enable("B"));
        assert!(draft.enable("A"));
        assert!(!draft.enable("B"));
        assert!(draft.enable("C"));
        assert!(!draft.move_to(0, 3));
        assert!(draft.move_to(0, 2));
        assert_eq!(draft.wanted(), ["A", "C", "B"]);
        assert!(draft.move_to(2, 1));
        assert_eq!(draft.wanted(), ["A", "B", "C"]);
        assert_eq!(open().wanted(), Vec::<String>::new());
        draft.save().unwrap();

        assert!(draft.disable(1));
        fs::remove_dir(folders.join("A")).unwrap();
        assert!(draft.save().is_err());
        fs::create_dir(folders.join("D")).unwrap();
        draft.rescan().unwrap();
        assert_eq!(draft.installed(), ["B", "C", "D"]);
        assert_eq!(draft.wanted(), ["A", "C"]);
        assert_eq!(open().wanted(), ["A", "B", "C"]);
        assert!(draft.disable(0));
        assert!(draft.enable("D"));
        draft.save().unwrap();
        assert_eq!(open().wanted(), ["C", "D"]);
        draft.clear();
        assert_eq!(open().wanted(), ["C", "D"]);
        draft.save().unwrap();
        assert_eq!(open().wanted(), Vec::<String>::new());
        assert_eq!(open().installed(), ["B", "C", "D"]);
    }

    #[test]
    fn a_duplicate_or_invalid_saved_row_can_be_removed_individually() {
        let settings = Scratch::new();
        let root = Scratch::new();
        fs::create_dir_all(root.0.join("maps/packs/Atlas")).unwrap();
        let key = root.0.canonicalize().unwrap();
        let data = serde_json::json!({(key.to_str().unwrap()): {"maps": ["Atlas", "..", "Atlas"]}});
        fs::write(settings.0.join(super::super::FILE), data.to_string()).unwrap();
        let mut draft = Selection::open(&settings.0, &root.0, Maps).unwrap();
        assert_eq!(draft.wanted(), ["Atlas", "..", "Atlas"]);
        assert!(!draft.disable(3));
        assert!(draft.disable(1));
        assert_eq!(draft.wanted(), ["Atlas", "Atlas"]);
        assert!(draft.save().is_err());
        assert!(draft.disable(0));
        draft.save().unwrap();
        assert_eq!(saved(&settings.0, &root.0, Maps).unwrap(), ["Atlas"]);
    }
}
