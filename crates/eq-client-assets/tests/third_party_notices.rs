//! Holds `THIRD-PARTY-NOTICES.md`, which every release ships, to `Cargo.lock`.
//!
//! The file names versions and commits by hand. When one of these packages
//! changes in the lock, this fails until someone has compared the new version's
//! licenses, sources and (for the font crates) embedded files with the notice.
//! A font the file doesn't cover fails too: a font file in this repository, or a
//! package with "font" in its name. A package that embeds a font and is named
//! otherwise, as `bevy_text` is, goes unnoticed until someone adds it here.

use std::{collections::BTreeSet, fs, path::Path};

/// Packages named for fonts that embed none.
const FONTLESS: [&str; 3] = ["font-types", "fontique", "read-fonts"];
const FONT_FILES: [&str; 6] = ["ttf", "otf", "ttc", "woff", "woff2", "fnt"];

/// A package as `Cargo.lock` holds it.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Locked {
    name: String,
    version: String,
    /// The commit of a Git package.
    commit: Option<String>,
}

fn locked(lock: &str) -> Vec<Locked> {
    lock.split("[[package]]")
        .skip(1)
        .map(|package| {
            let field = |key: &str| {
                package.lines().find_map(|line| {
                    line.strip_prefix(key)?
                        .strip_prefix(" = \"")?
                        .strip_suffix('"')
                        .map(str::to_owned)
                })
            };
            Locked {
                name: field("name").expect("a package has a name"),
                version: field("version").expect("a package has a version"),
                commit: field("source")
                    .filter(|source| source.starts_with("git+"))
                    .and_then(|source| Some(source.split_once('#')?.1.to_owned())),
            }
        })
        .collect()
}

/// What the notices must say about a locked package, or nothing for one the
/// file has no section on.
fn notice(package: &Locked) -> Option<String> {
    let Locked {
        name,
        version,
        commit,
    } = package;
    match name.as_str() {
        "bevy_text" | "epaint_default_fonts" => Some(format!("| `{name}` {version} |")),
        "libeq_eqg" => Some(format!("at commit `{}`", commit.as_ref()?)),
        "rustysynth" => Some(format!(
            "[rustysynth](https://github.com/sinshu/rustysynth)\n{version},"
        )),
        "symphonia" => Some(format!("Symphonia {version} crates")),
        _ if name.starts_with("symphonia-") => Some(format!("- [{name}](")),
        _ => None,
    }
}

/// The font files under a folder, hidden folders and build output (`target`,
/// `target-windows`) aside.
fn fonts(folder: &Path, found: &mut Vec<String>) {
    for entry in fs::read_dir(folder).expect("a folder") {
        let path = entry.expect("a folder's entry").path();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if path.is_dir() {
            if !name.starts_with("target") && !name.starts_with('.') {
                fonts(&path, found);
            }
        } else if path.extension().is_some_and(|extension| {
            FONT_FILES
                .iter()
                .any(|font| extension.eq_ignore_ascii_case(font))
        }) {
            found.push(name.into_owned());
        }
    }
}

#[test]
fn the_notices_cover_every_font() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |name: &str| fs::read_to_string(root.join(name)).expect("a file at the root");
    let mut found = Vec::new();
    fonts(&root, &mut found);
    let notices = read("THIRD-PARTY-NOTICES.md");
    for font in found {
        assert!(
            notices.contains(&format!("`{font}`")),
            "THIRD-PARTY-NOTICES.md does not name `{font}`: add it with its license"
        );
    }
    for package in locked(&read("Cargo.lock").replace("\r\n", "\n")) {
        assert!(
            !package.name.contains("font")
                || FONTLESS.contains(&package.name.as_str())
                || notice(&package).is_some(),
            "{} may embed a font: add its fonts to THIRD-PARTY-NOTICES.md and to `notice`, or \
             the package to FONTLESS",
            package.name
        );
    }
}

#[test]
fn the_notices_name_the_locked_versions() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |name: &str| {
        fs::read_to_string(root.join(name))
            .expect("a file at the workspace root")
            .replace("\r\n", "\n")
    };
    let notices = read("THIRD-PARTY-NOTICES.md");
    let mut covered = BTreeSet::new();
    for package in locked(&read("Cargo.lock")) {
        if let Some(words) = notice(&package) {
            assert!(
                notices.contains(&words),
                "THIRD-PARTY-NOTICES.md does not say {words:?}, but Cargo.lock holds {package:?}. \
                 Check that version's licenses and sources, then update its section."
            );
            covered.insert(package.name);
        }
    }
    for name in [
        "bevy_text",
        "epaint_default_fonts",
        "libeq_eqg",
        "rustysynth",
        "symphonia",
    ] {
        assert!(
            covered.contains(name),
            "Cargo.lock no longer holds {name}: remove its section from THIRD-PARTY-NOTICES.md \
             and its line here."
        );
    }
}

#[test]
fn the_notices_name_the_shader_compiler_a_release_carries() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |name: &str| fs::read_to_string(root.join(name)).expect("a file");
    let script = read("contrib/fetch-shader-compiler.ps1");
    let version = script
        .lines()
        .find_map(|line| line.strip_prefix("$Version = '")?.strip_suffix('\''))
        .expect("the script pins a version");
    let notices = read("THIRD-PARTY-NOTICES.md").replace("\r\n", "\n");
    assert!(
        notices.contains(&format!("Microsoft.Direct3D.DXC/{version})\n{version},")),
        "THIRD-PARTY-NOTICES.md does not name version {version} of the shader compiler: compare \
         that version's licenses with its section, then update it"
    );
}
