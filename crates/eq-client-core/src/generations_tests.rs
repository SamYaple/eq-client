//! Holds every crate to asking generation and server rules by name.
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

/// The enums that name a generation or a server, and their variants. What a
/// server does is asked of `ClientWorld::rules()`, so neither the server nor
/// the rules named after one belong in feature code.
const NAMED: [(&str, &[&str]); 4] = [
    ("GameDialect", &["Titanium", "EqMac", "Rof2"]),
    ("InstalledClient", &["Titanium", "EqMac", "Rof2"]),
    (
        "Server",
        &["Project1999", "EqEmu", "Takp", "Quarm", "EqEmuRof2"],
    ),
    ("MoveRules", &["EqEmu", "Takp", "Quarm"]),
];

/// Files that may name a generation outside a rules table, with how many
/// times and why. A change to a count is a new mention to look at: move a
/// decision into the crate's `generations.rs` rather than raise a number.
const ALLOWED: [(&str, usize, &str); 7] = [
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
        "crates/eq-client-world/src/zone_navmesh/profiles.rs",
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

/// `source` with its comments and its string and character literals replaced
/// by spaces, byte for byte, so that brackets and attributes can be read.
fn code_only(source: &str) -> Vec<u8> {
    let bytes = source.as_bytes();
    let mut code = bytes.to_vec();
    let mut at = 0;
    while at < bytes.len() {
        let end = literal_end(source, at);
        if end > at {
            code[at..end].fill(b' ');
            at = end;
        } else {
            at += 1;
        }
    }
    code
}

/// Where the comment or literal that starts at `at` ends, or `at` itself
/// where none starts there.
fn literal_end(source: &str, at: usize) -> usize {
    let bytes = source.as_bytes();
    let rest = &bytes[at..];
    let to = |length: Option<usize>| length.map_or(bytes.len(), |length| at + length);
    if rest.starts_with(b"//") {
        return to(rest.iter().position(|b| *b == b'\n'));
    }
    if rest.starts_with(b"/*") {
        let mut depth = 0_usize;
        let mut here = 0;
        while here < rest.len() {
            if rest[here..].starts_with(b"/*") {
                depth += 1;
                here += 2;
            } else if rest[here..].starts_with(b"*/") {
                depth -= 1;
                here += 2;
                if depth == 0 {
                    return at + here;
                }
            } else {
                here += 1;
            }
        }
        return bytes.len();
    }
    let within_word = at > 0 && (bytes[at - 1].is_ascii_alphanumeric() || bytes[at - 1] == b'_');
    if rest[0] == b'r' && (!within_word || matches!(bytes[at - 1], b'b' | b'c')) {
        let hashes = rest[1..].iter().take_while(|b| **b == b'#').count();
        if rest.get(1 + hashes) == Some(&b'"') {
            let mut closing = vec![b'"'];
            closing.resize(1 + hashes, b'#');
            let body = 2 + hashes;
            return to(rest[body..]
                .windows(closing.len())
                .position(|window| window == closing)
                .map(|length| body + length + closing.len()));
        }
        return at;
    }
    let quote = rest[0];
    // A quote that closes on no single character opens a lifetime.
    let character = quote == b'\''
        && (rest.get(1) == Some(&b'\\')
            || source[at + 1..]
                .chars()
                .next()
                .is_some_and(|c| rest.get(1 + c.len_utf8()) == Some(&b'\'')));
    if quote != b'"' && !character {
        return at;
    }
    let mut here = 1;
    while here < rest.len() {
        match rest[here] {
            b'\\' => here += 2,
            b if b == quote => return at + here + 1,
            _ => here += 1,
        }
    }
    bytes.len()
}

/// `source` without the items marked `#[cfg(test)]`. Only the marked item is
/// left out: a `mod tests;` near the top of a file does not hide the code
/// under it.
fn without_tests(source: &str) -> String {
    const MARK: &[u8] = b"#[cfg(test)]";
    let code = code_only(source);
    let mut kept = String::new();
    let mut from = 0;
    while let Some(mark) = code[from..]
        .windows(MARK.len())
        .position(|window| window == MARK)
    {
        kept.push_str(&source[from..from + mark]);
        from = item_end(&code, from + mark + MARK.len());
    }
    kept.push_str(&source[from..]);
    kept
}

/// Where the item that starts at `from` ends: past its closing brace, or past
/// the `;` or the line-ending `,` of an item without one. Attributes under the
/// first belong to the item.
fn item_end(code: &[u8], from: usize) -> usize {
    let mut depth = 0_usize;
    for (at, byte) in code.iter().enumerate().skip(from) {
        match byte {
            b'(' | b'[' | b'{' => depth += 1,
            // The marked item was the last of the block that closes here.
            b')' | b']' | b'}' if depth == 0 => return at,
            b')' | b']' => depth -= 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return at + 1;
                }
            }
            b';' if depth == 0 => return at + 1,
            // Comments are blank here, so one after the comma ends the line too.
            b',' if depth == 0
                && code[at + 1..]
                    .iter()
                    .find(|next| !matches!(next, b' ' | b'\t'))
                    .is_none_or(|next| *next == b'\n') =>
            {
                return at + 1;
            }
            _ => {}
        }
    }
    code.len()
}

/// How many times `source` names a generation outside its test-only items.
fn mentions(source: &str) -> usize {
    let code = &without_tests(source);
    let mut found = 0;
    for (name, variants) in NAMED {
        for (at, _) in code.match_indices(name) {
            let before = code[..at].chars().next_back();
            if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                continue;
            }
            let Some(rest) = code[at + name.len()..].strip_prefix("::") else {
                continue;
            };
            if variants.iter().any(|variant| {
                rest.strip_prefix(variant).is_some_and(|after| {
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
fn the_scanner_counts_generation_names_outside_test_only_items() {
    assert_eq!(
        mentions("match d { GameDialect::Titanium => 1, _ => 2 }"),
        1
    );
    assert_eq!(
        mentions("a == crate::InstalledClient::EqMac || b == InstalledClient::Rof2"),
        2
    );
    assert_eq!(
        mentions("rules == MoveRules::Quarm || server == server_rules::Server::Takp"),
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
    // Only the marked item is left out, whatever it is.
    for item in [
        "mod tests;",
        "pub(crate) mod tests;",
        "use a::{B, C};",
        "#[path = \"x.rs\"]\nmod tests;",
        "fn a<'a>(b: &'a str) -> [u8; 2] {\n    GameDialect::Titanium;\n    ['{', '\\'']\n}",
        "mod tests {\n    const A: &str = \"}\";\n    // }\n    const B: &str = r#\"\"}\"#;\n    GameDialect::Titanium\n}",
    ] {
        let source = format!("#[cfg(test)]\n{item}\nfn b() {{ GameDialect::EqMac }}\n");
        assert_eq!(mentions(&source), 1, "{item}");
    }
    assert_eq!(
        mentions("struct A {\n    #[cfg(test)]\n    b: B,\n    c: C,\n}\nGameDialect::EqMac"),
        1
    );
    // A comment after a marked field or arm does not hide the next one.
    for after in ["", " ", " // Why.", " /* Why. */", "\t// a, b"] {
        let source = format!(
            "match d {{\n    #[cfg(test)]\n    D::A => f(1, 2),{after}\n    GameDialect::EqMac => 1,\n}}"
        );
        assert_eq!(mentions(&source), 1, "{after:?}");
    }
    assert_eq!(
        mentions("const A: &str = \"#[cfg(test)]\";\nGameDialect::EqMac {}"),
        1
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
        "a generation or a server is named outside a rules table: ask a named rule in the \
         crate's generations.rs, or the world's server rules, instead"
    );
}
