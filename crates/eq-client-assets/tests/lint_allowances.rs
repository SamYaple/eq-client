//! Keeps the number of lint allowances from growing unnoticed.
//!
//! Every `#[allow(..)]` and `#[expect(..)]` in the workspace's sources, those
//! a `#[cfg_attr(..)]` applies included, is counted by lint name and compared
//! with the ceilings below. Adding an allowance past a ceiling fails this
//! test: fix the code, or raise the ceiling in the same change so a reviewer
//! sees it. When an allowance is removed, lower its ceiling to the count the
//! failure message prints for `under`, so the room is not quietly used up
//! again. A lint with no line here has a ceiling of zero. See
//! docs/development.md, "Lint allowances".

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

/// The most allowances each lint may have across the workspace.
const CEILINGS: &[(&str, usize)] = &[
    ("clippy::cast_possible_truncation", 103),
    ("clippy::cast_possible_wrap", 2),
    ("clippy::cast_precision_loss", 79),
    ("clippy::cast_sign_loss", 47),
    ("clippy::float_cmp", 5),
    ("clippy::missing_panics_doc", 1),
    ("clippy::naive_bytecount", 1),
    ("clippy::needless_pass_by_value", 3),
    ("clippy::struct_excessive_bools", 56),
    ("clippy::struct_field_names", 1),
    ("clippy::too_many_arguments", 85),
    ("clippy::too_many_lines", 124),
    ("clippy::type_complexity", 27),
    ("clippy::unnecessary_wraps", 4),
    ("clippy::unused_self", 3),
    ("clippy::wildcard_imports", 1),
    ("dead_code", 3),
    ("deprecated", 1),
];

/// The lint names inside each allowance attribute of `text`.
fn allowed(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = text;
    while let Some((at, conditional)) = [
        ("[allow(", false),
        ("[expect(", false),
        ("[cfg_attr(", true),
    ]
    .iter()
    .filter_map(|(opening, conditional)| {
        rest.find(opening)
            .map(|at| (at + opening.len(), *conditional))
    })
    .min()
    {
        rest = &rest[at..];
        let body = body(rest);
        if conditional {
            // The attributes it applies, after its condition, are read as if
            // each stood in brackets of its own.
            for attribute in list(body).into_iter().skip(1) {
                names.extend(allowed(&format!("[{attribute}]")));
            }
        } else {
            names.extend(lints(body));
        }
        rest = &rest[body.len()..];
    }
    names
}

/// The text of an attribute's list up to its closing parenthesis, with
/// quoted reasons passed over whole.
fn body(text: &str) -> &str {
    let mut depth = 1_usize;
    let mut quoted = false;
    let mut escaped = false;
    for (at, letter) in text.char_indices() {
        if quoted {
            match letter {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => quoted = false,
                _ => {}
            }
            continue;
        }
        match letter {
            '"' => quoted = true,
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return &text[..at];
                }
            }
            _ => {}
        }
    }
    text
}

/// The lint names in an attribute's list, leaving out its reason.
fn lints(body: &str) -> Vec<String> {
    list(body)
        .into_iter()
        .filter(|name| !name.starts_with("reason"))
        .map(str::to_owned)
        .collect()
}

/// The entries of an attribute's list, split at the commas outside quotes and
/// inner parentheses.
fn list(body: &str) -> Vec<&str> {
    let mut entries = Vec::new();
    let mut depth = 0_usize;
    let mut quoted = false;
    let mut escaped = false;
    let mut start = 0;
    for (at, letter) in body.char_indices() {
        if quoted {
            match letter {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => quoted = false,
                _ => {}
            }
            continue;
        }
        match letter {
            '"' => quoted = true,
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                entries.push(&body[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    entries.push(&body[start..]);
    entries
        .into_iter()
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .collect()
}

/// Every Rust source under `directory`, outside build output.
fn sources(directory: &Path, into: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            // Cargo's output folder stands beside a manifest; a source module
            // may be named target too.
            let build_output = path.file_name().is_some_and(|name| name == "target")
                && directory.join("Cargo.toml").is_file();
            if !build_output {
                sources(&path, into);
            }
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            into.push(path);
        }
    }
}

#[test]
fn no_lint_has_more_allowances_than_its_ceiling() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    sources(&root.join("crates"), &mut files);
    sources(&root.join("apps"), &mut files);
    assert!(
        !files.is_empty(),
        "no sources found under {}",
        root.display()
    );
    let this = Path::new(file!()).file_name();
    let mut counts = BTreeMap::<String, usize>::new();
    for file in files.iter().filter(|file| file.file_name() != this) {
        let text = fs::read_to_string(file).unwrap_or_default();
        for name in allowed(&text) {
            *counts.entry(name).or_default() += 1;
        }
    }
    let ceilings: BTreeMap<&str, usize> = CEILINGS.iter().copied().collect();
    let over: Vec<String> = counts
        .iter()
        .filter(|(name, count)| **count > ceilings.get(name.as_str()).copied().unwrap_or(0))
        .map(|(name, count)| {
            let ceiling = ceilings.get(name.as_str()).copied().unwrap_or(0);
            format!("{name}: {count} allowances, ceiling {ceiling}")
        })
        .collect();
    let under: Vec<String> = ceilings
        .iter()
        .filter_map(|(name, ceiling)| {
            let count = counts.get(*name).copied().unwrap_or(0);
            (count < *ceiling).then(|| format!("{name}: {count} (ceiling {ceiling})"))
        })
        .collect();
    assert!(
        over.is_empty(),
        "lint allowances grew past their ceilings; fix the code or raise the ceiling in \
         tests/lint_allowances.rs in the same change:\n{}\nunder their ceilings (lower these): \
         {under:?}",
        over.join("\n")
    );
}

#[test]
fn the_count_reads_each_form_of_allowance() {
    let text = "#[allow(clippy::too_many_lines)]\nfn a() {}\n\
                #![allow(\n    clippy::wildcard_imports,\n    reason = \"one, (two)\"\n)]\n\
                #[expect(clippy::cast_sign_loss, clippy::float_cmp, reason = \"x\")]\n\
                #[cfg_attr(test, allow(dead_code))]\n\
                #[cfg_attr(\n    all(windows, not(test)),\n    derive(Clone),\n    \
                expect(unused, clippy::float_cmp, reason = \"a), b\")\n)]\n\
                #[cfg_attr(test, derive(Default))]\n";
    assert_eq!(
        allowed(text),
        [
            "clippy::too_many_lines",
            "clippy::wildcard_imports",
            "clippy::cast_sign_loss",
            "clippy::float_cmp",
            "dead_code",
            "unused",
            "clippy::float_cmp",
        ]
    );
}
