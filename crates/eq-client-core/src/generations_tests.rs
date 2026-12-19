//! Holds every crate to asking generation rules by name.
//!
//! Feature code names no generation: a decision by server dialect or by
//! installed client is a named rule in its crate's `generations.rs`. This
//! reads the workspace's sources and fails on a generation named anywhere
//! else, beyond the few places listed here that pick a generation without
//! deciding by one.
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

/// The generation enums' own names, each followed by `::` and a variant.
const ENUMS: [&str; 2] = ["GameDialect", "InstalledClient"];
const GENERATIONS: [&str; 3] = ["Titanium", "EqMac", "Rof2"];

/// Files that may name a generation outside a rules table, with how many
/// times and why. A change to a count is a new mention to look at: move a
/// decision into the crate's `generations.rs` rather than raise a number.
const ALLOWED: [(&str, usize, &str); 8] = [
    (
        "crates/eq-client-assets/src/skills.rs",
        4,
        "maps an installed client to its program's skill data; the assets crate keeps its rules on `InstalledClient` itself",
    ),
    (
        "crates/eq-client-core/src/chat_filters.rs",
        1,
        "the filter file keeps Titanium's order of choices, whatever the server",
    ),
    (
        "crates/eq-client-core/src/doors.rs",
        2,
        "a door table starts as Titanium's until the session names its dialect",
    ),
    (
        "crates/eq-client-render/src/keys.rs",
        1,
        "the default key map with no installation is Titanium's",
    ),
    (
        "crates/eq-client-state/src/spell_names.rs",
        1,
        "a test-only parser entry reads the Titanium spell file",
    ),
    (
        "crates/eq-client-render/src/skinned/presentation/stamina.rs",
        1,
        "the stamina text is only reached under the Titanium rule and scales as Titanium does",
    ),
    (
        "crates/eq-client-render/src/zone_navmesh/profiles.rs",
        1,
        "the recorded navigation profile is Titanium's",
    ),
    (
        "apps/eq-client/src/logins.rs",
        1,
        "a folder no preset names is read as Titanium's until one does",
    ),
];

/// Whether a source file is test-only by where it sits or what it is called.
fn test_only(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name == "tests.rs"
        || name.ends_with("_tests.rs")
        || path.contains("/tests/")
        || path.contains("_tests/")
        || name == "bench.rs"
        || path.contains("/bench/")
        || name == "probes.rs"
        || path.contains("/probes/")
        || name == "carrier_walls.rs"
}

/// How many times `source` names a generation before its inline test module.
fn mentions(source: &str) -> usize {
    let mut code = source;
    for opening in ["#[cfg(test)]\nmod ", "#[cfg(test)]\npub(crate) mod "] {
        if let Some(at) = code.find(opening)
            && (at == 0 || code.as_bytes()[at - 1] == b'\n')
        {
            code = &code[..at];
        }
    }
    let mut found = 0;
    for name in ENUMS {
        for (at, _) in code.match_indices(name) {
            let before = code[..at].chars().next_back();
            if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                continue;
            }
            let Some(rest) = code[at + name.len()..].strip_prefix("::") else {
                continue;
            };
            if GENERATIONS.iter().any(|generation| {
                rest.strip_prefix(generation).is_some_and(|after| {
                    !after
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_alphanumeric() || c == '_')
                })
            }) {
                found += 1;
            }
        }
    }
    found
}

fn sources(directory: &Path, into: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            sources(&path, into);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            into.push(path);
        }
    }
}

#[test]
fn the_scanner_counts_generation_names_and_stops_at_inline_tests() {
    assert_eq!(
        mentions("match d { GameDialect::Titanium => 1, _ => 2 }"),
        1
    );
    assert_eq!(
        mentions("a == crate::InstalledClient::EqMac || b == InstalledClient::Rof2"),
        2
    );
    assert_eq!(
        mentions("MyGameDialect::Titanium GameDialect::TitaniumX"),
        0
    );
    assert_eq!(
        mentions("GameDialect::from(protocol) InstalledClient::detect(x)"),
        0
    );
    assert_eq!(
        mentions("fn a() {}\n#[cfg(test)]\nmod tests {\n    GameDialect::Titanium\n}\n"),
        0
    );
}

#[test]
fn feature_code_names_no_generation_outside_the_rules_tables() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for crates in ["crates", "apps"] {
        let Ok(entries) = fs::read_dir(root.join(crates)) else {
            continue;
        };
        for entry in entries.flatten() {
            sources(&entry.path().join("src"), &mut files);
        }
    }
    assert!(files.len() > 100, "the workspace's sources were not found");
    let mut found = BTreeMap::new();
    for file in files {
        let path = file
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if test_only(&path) || path.ends_with("/src/generations.rs") {
            continue;
        }
        let count = mentions(&fs::read_to_string(&file).unwrap().replace("\r\n", "\n"));
        if count > 0 {
            found.insert(path, count);
        }
    }
    let allowed: BTreeMap<String, usize> = ALLOWED
        .iter()
        .map(|(path, count, _)| ((*path).to_owned(), *count))
        .collect();
    assert_eq!(
        found, allowed,
        "a generation is named outside a rules table: ask a named rule in the crate's \
         generations.rs instead"
    );
}
