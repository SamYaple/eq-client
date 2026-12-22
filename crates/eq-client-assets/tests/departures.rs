//! Keep `docs/departures.md` and the source's labelled departures the same.
use std::collections::BTreeSet;
use std::path::Path;

/// The source's text on one line, without what starts a comment's lines.
fn flat(text: &str) -> String {
    text.lines()
        .flat_map(|line| {
            line.trim_start()
                .trim_start_matches('/')
                .trim_start_matches('!')
                .split_whitespace()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The name after each "labelled departure"; the words around one with none.
fn names(text: &str) -> Vec<Result<String, String>> {
    let text = flat(text);
    let lower = text.to_ascii_lowercase();
    [
        "labelled departure",
        "stated departure",
        "permissive departure",
    ]
    .into_iter()
    .flat_map(|words| lower.match_indices(words))
    .map(|(at, words)| {
        let rest = &text[at + words.len()..];
        rest.strip_prefix(" `")
            .filter(|_| words.starts_with("labelled"))
            .and_then(|rest| rest.split_once('`'))
            .map(|(name, _)| name.to_owned())
            .ok_or_else(|| lower[at..].chars().take(80).collect())
    })
    .collect()
}

fn walk(directory: &Path, found: &mut BTreeSet<String>) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            if path.file_name().is_none_or(|name| name != "target") {
                walk(&path, found);
            }
        } else if path.extension().is_some_and(|kind| kind == "rs")
            && !path.ends_with("tests/departures.rs")
        {
            for name in names(&std::fs::read_to_string(&path).unwrap()) {
                match name {
                    Ok(name) => found.insert(name),
                    Err(words) => panic!(
                        "{}: write \"labelled departure `name`\" and list it in \
                         docs/departures.md: {words}",
                        path.display()
                    ),
                };
            }
        }
    }
}

#[test]
fn a_name_is_read_across_a_comments_lines_and_a_missing_one_is_seen() {
    let text =
        "/// It differs (labelled\n    /// departure `one-way`, 6.1).\n// A stated departure.";
    assert_eq!(
        names(text),
        [Ok("one-way".into()), Err("stated departure.".into())]
    );
}

#[test]
fn every_labelled_departure_is_listed_and_every_listed_one_is_labelled() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut labelled = BTreeSet::new();
    for sources in ["apps", "crates"] {
        walk(&root.join(sources), &mut labelled);
    }
    let list = std::fs::read_to_string(root.join("docs/departures.md")).unwrap();
    let listed: BTreeSet<String> = list
        .lines()
        .filter_map(|line| Some(line.strip_prefix("| `")?.split_once('`')?.0.to_owned()))
        .collect();
    assert_eq!(labelled, listed);
}
