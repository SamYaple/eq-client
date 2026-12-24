//! Where the installation keeps each archive this crate reads, by its role.
//!
//! Most archives read are S3D (PFS) files named by a stem, such as
//! `qeynos`, `qeynos_obj` or `global_chr`. The stems are named here and the
//! file for a stem is found here. A zone's own archive may instead be the
//! EQG newer installations carry; which of the two a zone uses is decided
//! here too, by [`zone_file`], from the files the installation has and the
//! [`ZoneLayout`] asked for: no zone is named. Tests and probes
//! that build their own archives keep their literal file names.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use crate::ZoneLayout;

/// The two formats a zone's own archive comes in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Format {
    /// The classic S3D archive holding a WLD.
    Classic,
    /// The EQG archive holding a zone descriptor.
    Eqg,
}

/// The file that holds a zone's terrain, collision and regions.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ZoneFile {
    /// The chosen file; the classic path when the zone has neither.
    pub(crate) path: PathBuf,
    /// The format of the chosen file.
    pub(crate) format: Format,
    /// Whether the installation has an EQG of this zone, chosen or not.
    pub(crate) has_eqg: bool,
    /// Whether the EQG was chosen over a classic archive that is there too.
    pub(crate) revamped: bool,
}

/// The file in `directory` that holds the EQG archive `stem`.
pub(crate) fn eqg_path(directory: &Path, stem: &str) -> PathBuf {
    directory.join(eqg_name(stem))
}

pub(crate) fn eqg_name(stem: &str) -> String {
    format!("{stem}.eqg")
}

/// Chooses a zone's own archive by the files installed, the same way for
/// every zone: the layout's own archive when that is installed, else the
/// other one when that is, else the classic path, whose read then reports
/// the missing file. An EQG without a descriptor is not a zone's own archive
/// where there is a classic one. Choosing reads no more than an EQG's member
/// names: a chosen file may still be refused by its reader, and is never
/// swapped for the other one then.
///
/// The original program (`eqgame.exe` 0x444116) tries the EQG first. Online,
/// [`crate::layout_on_server`] chooses the layout.
///
/// # Errors
/// The error of opening an EQG that is there but cannot be opened, when the
/// zone has no classic archive.
pub(crate) fn zone_file(
    directory: &Path,
    short_name: &str,
    layout: ZoneLayout,
) -> Result<ZoneFile, (PathBuf, io::Error)> {
    let classic = path(directory, zone(short_name));
    let eqg = eqg_path(directory, zone(short_name));
    let missing = |file: &Path| match File::open(file) {
        Ok(_) => Ok(false),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(error),
    };
    // The layout's archive that is there but cannot be opened is still the
    // zone's file: its read reports why.
    if layout == ZoneLayout::Revamped && !missing(&eqg).unwrap_or(false) && !lacks_descriptor(&eqg)
    {
        return Ok(ZoneFile {
            path: eqg,
            format: Format::Eqg,
            has_eqg: true,
            revamped: !missing(&classic).unwrap_or(false),
        });
    }
    if !missing(&classic).unwrap_or(false) {
        return Ok(ZoneFile {
            path: classic,
            format: Format::Classic,
            has_eqg: !missing(&eqg).unwrap_or(false),
            revamped: false,
        });
    }
    match missing(&eqg) {
        Ok(false) => Ok(ZoneFile {
            path: eqg,
            format: Format::Eqg,
            has_eqg: true,
            revamped: false,
        }),
        Ok(true) => Ok(ZoneFile {
            path: classic,
            format: Format::Classic,
            has_eqg: false,
            revamped: false,
        }),
        Err(error) => Err((eqg, error)),
    }
}

/// Whether the installation has this zone's own archive, in either format.
#[must_use]
pub fn has_zone(directory: &Path, short_name: &str) -> bool {
    zone_file(directory, short_name, ZoneLayout::Classic).is_ok_and(|file| file.path.is_file())
}

/// Whether an EQG can be read and has no zone descriptor, inside or beside
/// it: models only, with nothing that places them. The original would show
/// those models alone (`EQGraphicsDX9.dll` 0x10054d10). An installed classic
/// zone is the better answer, so this departs from it.
fn lacks_descriptor(eqg: &Path) -> bool {
    if loose_descriptor(eqg).is_some() {
        return false;
    }
    crate::Archive::open(eqg)
        .and_then(|mut archive| Ok(archive.filenames()?))
        .is_ok_and(|names| !names.iter().any(|name| is_descriptor(name)))
}

/// The zone descriptor beside an EQG: the archive's own name with the other
/// extension (`EQGraphicsDX9.dll` 0x10054ec4), in any case, since Nektulos's
/// differs from its archive's.
pub(crate) fn loose_descriptor(eqg: &Path) -> Option<PathBuf> {
    let name = eqg.with_extension("zon");
    let file = find(eqg.parent()?, name.file_name()?.to_str()?);
    file.exists().then_some(file)
}

/// Finds a file in a folder by name, ignoring case, as installations copied
/// between systems name them either way.
pub(crate) fn find(directory: &Path, name: &str) -> PathBuf {
    let exact = directory.join(name);
    if exact.exists() {
        return exact;
    }
    std::fs::read_dir(directory)
        .ok()
        .and_then(|entries| {
            entries.filter_map(Result::ok).find(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .is_some_and(|found| found.eq_ignore_ascii_case(name))
            })
        })
        .map_or(exact, |entry| entry.path())
}

/// Whether an EQG's member is a zone descriptor, by its extension alone.
pub(crate) fn is_descriptor(member: &str) -> bool {
    member
        .rsplit_once('.')
        .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("zon"))
}

/// The file in `directory` that holds the archive `stem`.
pub(crate) fn path(directory: &Path, stem: &str) -> PathBuf {
    directory.join(s3d_name(stem))
}

pub(crate) fn s3d_name(stem: &str) -> String {
    format!("{stem}.s3d")
}

/// A zone's own archive: its terrain, collision and regions.
pub(crate) fn zone(short_name: &str) -> &str {
    short_name
}

/// A zone's object archive: the models its placements draw.
pub(crate) fn zone_objects(short_name: &str) -> String {
    format!("{short_name}_obj")
}

/// A zone's character archive: the models its own spawns draw first.
pub(crate) fn zone_characters(short_name: &str) -> String {
    format!("{short_name}_chr")
}

/// The global character archives, in the order a model is looked for in
/// them after a zone's own.
pub(crate) fn global_characters() -> impl Iterator<Item = String> {
    std::iter::once("global_chr".to_owned()).chain((2..=7).map(|i| format!("global{i}_chr")))
}

/// The global archive that adds later movements to those of the players' and
/// their like in the others: the relaxed stance and its idle move, and most
/// emotes. The program has them beside the rest, because it takes each clip
/// from the first archive that has it (EQGraphicsDX9.dll 0x1001ce00).
pub(crate) const LATER_MOVEMENTS: &str = "global3_chr";

/// The classic item archives, searched in this order; each holds a WLD of
/// the same name. An installation may lack the later ones.
pub(crate) const ITEMS: [&str; 7] = [
    "gequip", "gequip2", "gequip3", "gequip4", "gequip5", "gequip6", "gequip8",
];

/// The archives that hold the worn equipment models of the newer player
/// models, in the order they are looked in.
pub(crate) const EQUIPMENT: [&str; 2] = ["lgequip", "lgequip2"];

#[cfg(test)]
mod tests {
    use super::*;

    /// What `zone_file` chooses for `zone` in an install holding `files`,
    /// under the default layout.
    fn chosen(zone: &str, files: &[&str]) -> (String, Format, bool) {
        chosen_for(zone, files, ZoneLayout::default())
    }

    fn chosen_for(zone: &str, files: &[&str], layout: ZoneLayout) -> (String, Format, bool) {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let install = std::env::temp_dir().join(format!(
            "eq-zone-file-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&install).unwrap();
        for file in files {
            std::fs::write(install.join(file), b"").unwrap();
        }
        let file = zone_file(&install, zone, layout).unwrap();
        std::fs::remove_dir_all(&install).unwrap();
        let name = file.path.file_name().unwrap().to_str().unwrap().to_owned();
        (name, file.format, file.has_eqg)
    }

    #[test]
    fn a_zone_uses_its_classic_archive_when_installed_and_its_eqg_only_otherwise() {
        for zone in ["first", "second"] {
            let classic = format!("{zone}.s3d");
            let eqg = format!("{zone}.eqg");
            assert_eq!(
                chosen(zone, &[&classic]),
                (classic.clone(), Format::Classic, false)
            );
            assert_eq!(chosen(zone, &[&eqg]), (eqg.clone(), Format::Eqg, true));
            assert_eq!(
                chosen(zone, &[&classic, &eqg]),
                (classic.clone(), Format::Classic, true)
            );
            assert_eq!(chosen(zone, &[]), (classic.clone(), Format::Classic, false));
            // Another zone's files choose nothing for this one.
            assert_eq!(
                chosen(zone, &["other.eqg", "other.s3d"]),
                (classic, Format::Classic, false)
            );
        }
    }

    #[test]
    fn a_zone_is_installed_with_its_own_archive_in_either_format() {
        let install =
            std::env::temp_dir().join(format!("eq-client-has-zone-{}", std::process::id()));
        std::fs::create_dir_all(&install).unwrap();
        for file in ["first.s3d", "second.eqg", "third_obj.s3d"] {
            std::fs::write(install.join(file), b"").unwrap();
        }
        let has = ["first", "second", "third"].map(|zone| has_zone(&install, zone));
        std::fs::remove_dir_all(&install).unwrap();
        assert_eq!(has, [true, true, false]);
    }

    #[test]
    fn the_revamped_layout_changes_only_a_zone_installed_both_ways() {
        let revamped = |files: &[&str]| chosen_for("zone", files, ZoneLayout::Revamped);
        assert_eq!(
            revamped(&["zone.s3d", "zone.eqg"]),
            ("zone.eqg".to_owned(), Format::Eqg, true)
        );
        for files in [
            &["zone.s3d"][..],
            &["zone.eqg"],
            &[],
            &["other.eqg", "zone.s3d"],
        ] {
            assert_eq!(revamped(files), chosen("zone", files), "{files:?}");
        }
    }

    #[test]
    fn each_role_names_the_s3d_archive_it_did_before() {
        let directory = Path::new("install");
        assert_eq!(
            path(directory, zone("qeynos")),
            directory.join("qeynos.s3d")
        );
        assert_eq!(
            path(directory, &zone_objects("qeynos")),
            directory.join("qeynos_obj.s3d")
        );
        assert_eq!(
            path(directory, &zone_characters("qeynos")),
            directory.join("qeynos_chr.s3d")
        );
        assert_eq!(
            global_characters().collect::<Vec<_>>(),
            [
                "global_chr",
                "global2_chr",
                "global3_chr",
                "global4_chr",
                "global5_chr",
                "global6_chr",
                "global7_chr"
            ]
        );
        assert_eq!(
            EQUIPMENT.map(|stem| path(directory, stem)),
            [
                directory.join("lgequip.s3d"),
                directory.join("lgequip2.s3d")
            ]
        );
    }
}
