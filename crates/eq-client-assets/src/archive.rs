//! An open archive whose errors say which file they are about.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use libeq::pfs::PfsReader;
use thiserror::Error;

use crate::LoadError;

/// Why an S3D, EQG or sound archive could not be read.
#[derive(Debug, Error)]
#[error("{}{}: {source}", path.display(), member.as_ref().map(|name| format!(", {name}")).unwrap_or_default())]
pub struct ArchiveError {
    /// The archive.
    pub path: PathBuf,
    /// The file inside it, or None when the archive itself was refused.
    pub member: Option<String>,
    /// What its reader said.
    pub source: libeq::pfs::Error,
}

/// An open S3D, EQG or sound archive.
pub(crate) struct Archive<R = File> {
    path: PathBuf,
    reader: PfsReader<R>,
}

impl Archive {
    /// Opens the archive at `path`.
    pub(crate) fn open(path: &Path) -> Result<Self, LoadError> {
        let file = File::open(path).map_err(|source| LoadError::OpenArchive {
            path: path.to_owned(),
            source,
        })?;
        Ok(Self::new(file, path)?)
    }

    /// Opens the archive at `path`, or None when there is no such file.
    pub(crate) fn open_installed(path: &Path) -> Result<Option<Self>, LoadError> {
        match Self::open(path) {
            Err(LoadError::OpenArchive { source, .. })
                if source.kind() == io::ErrorKind::NotFound =>
            {
                Ok(None)
            }
            result => result.map(Some),
        }
    }
}

impl<R: io::Read + io::Seek> Archive<R> {
    /// Reads an archive's index. Errors name it by `path`.
    pub(crate) fn new(reader: R, path: &Path) -> Result<Self, ArchiveError> {
        match PfsReader::open(reader) {
            Ok(reader) => Ok(Self {
                path: path.to_owned(),
                reader,
            }),
            Err(source) => Err(ArchiveError {
                path: path.to_owned(),
                member: None,
                source,
            }),
        }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// The bytes of a file inside the archive, or None when it has none of
    /// that name.
    pub(crate) fn get(&mut self, member: &str) -> Result<Option<Vec<u8>>, ArchiveError> {
        self.reader.get(member).map_err(|source| ArchiveError {
            path: self.path.clone(),
            member: Some(member.to_owned()),
            source,
        })
    }

    /// The names of the files inside the archive.
    pub(crate) fn filenames(&mut self) -> Result<Vec<String>, ArchiveError> {
        self.reader.filenames().map_err(|source| ArchiveError {
            path: self.path.clone(),
            member: None,
            source,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_world::{archive, damage_first_block};

    #[test]
    fn a_refused_file_is_reported_with_its_archive() {
        let path = Path::new("install/lake.s3d");
        let mut bytes = archive(&[("lake.wld", vec![7; 20])]);
        damage_first_block(&mut bytes);
        let mut damaged = Archive::new(io::Cursor::new(bytes), path).unwrap();
        assert_eq!(damaged.filenames().unwrap(), ["lake.wld"]);
        let error = LoadError::from(damaged.get("lake.wld").unwrap_err()).to_string();
        for part in ["lake.s3d, lake.wld: ", "does not match declared size"] {
            assert!(error.contains(part), "{error}");
        }

        let error = Archive::new(io::Cursor::new(b"not an archive"), path)
            .err()
            .unwrap();
        assert!(error.to_string().contains("lake.s3d: "), "{error}");
    }
}
