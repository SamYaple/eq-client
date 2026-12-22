//! Holds `THIRD-PARTY-NOTICES.md`, which every release ships, to `Cargo.lock`.
//!
//! The file names versions and commits by hand. When one of these packages
//! changes in the lock, this fails until someone has compared the new version's
//! licenses, sources and (for the font crates) embedded files with the notice.

use std::{collections::BTreeSet, fs, path::Path};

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
