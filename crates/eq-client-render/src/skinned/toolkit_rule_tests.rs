//! The rule that the skin toolkit names no window and no feature: it draws
//! what a skin describes, and asks the window what each piece is
//! ([`super::SkinWindow`], through the table in `window_skins`). So a new
//! window, or a new control in one, changes its own module and not the
//! toolkit.
use std::path::{Path, PathBuf};

/// The toolkit: the skin's windows and what every window is built from. Each
/// name is a file of the crate's `src`, with the folder of that name.
const TOOLKIT: [&str; 17] = [
    "button_trace",
    "changes",
    "clicks",
    "controls_base",
    "escape",
    "keys",
    "list_cells",
    "mouse",
    "navigation",
    "options",
    "outbox",
    "profile_files",
    "sheets",
    "skin",
    "skinned",
    "theme",
    "tooltip",
];

/// The crate's modules the toolkit may use besides itself: the session's
/// state and what it told, the generation rules table, the clock, the figures
/// a measurement reports, and the script that may hold the pointer and the
/// keys.
const SHARED: [&str; 6] = [
    "figures",
    "generations",
    "online",
    "real_clock",
    "script",
    "told",
];

/// Windows the skin's own files still name: the player window, which says
/// whether the skin draws the HUD at all, and the map, which keeps its own
/// lock.
const NAMED: [(&str, &str); 2] = [("skinned.rs", "Player"), ("skinned/looks.rs", "Map")];

/// The name at the start of this text.
fn name(text: &str) -> &str {
    let end = text
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(text.len());
    &text[..end]
}

/// Where the block that opens at the start of this text ends, or its last
/// character without one.
fn block_end(text: &str) -> usize {
    let mut depth = 0;
    for (at, c) in text.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return at + 1;
                }
            }
            _ => {}
        }
    }
    text.len()
}

/// A file's text without its comments, its tests and the table of the skin's
/// files, which lists every window.
fn code(text: &str) -> String {
    let mut code: String = text
        .lines()
        .flat_map(|line| [line.split("//").next().unwrap_or_default(), "\n"])
        .collect();
    for start in ["#[cfg(test)]", "fn source(id: WindowId)"] {
        while let Some(at) = code.find(start) {
            let item = &code[at..];
            let block = item.find('{').unwrap_or(item.len());
            let end = match item.find(';') {
                Some(end) if end < block => end + 1,
                _ => block + block_end(&item[block..]),
            };
            code.replace_range(at..at + end, "");
        }
    }
    code
}

/// The crate's modules that a file's code names, by a path from the crate's
/// root or up from its own place.
fn modules(file: &str, code: &str) -> Vec<String> {
    let depth = file.trim_end_matches(".rs").split('/').count();
    let mut found = Vec::new();
    let roots = ["crate::".to_owned(), "super::".repeat(depth)];
    for root in &roots {
        for (at, _) in code.match_indices(root.as_str()) {
            let before = code[..at].chars().next_back();
            if before.is_some_and(|c| c == ':' || c == '_' || c.is_ascii_alphanumeric()) {
                continue;
            }
            let rest = &code[at + root.len()..];
            if !rest.starts_with('{') {
                found.push(name(rest).to_owned());
                continue;
            }
            // The names of `use crate::{a::b, c}` that stand at its first level.
            let mut depth = 0;
            for part in rest[1..block_end(rest) - 1].split_inclusive(['{', '}', ',']) {
                let word = name(part.trim_start());
                if depth == 0 && !word.is_empty() {
                    found.push(word.to_owned());
                }
                depth += i32::from(part.ends_with('{')) - i32::from(part.ends_with('}'));
            }
        }
    }
    // The crate's own root types are spelled as types are.
    found.retain(|module| module.starts_with(|c: char| c.is_ascii_lowercase()));
    found
}

/// What a toolkit file's text breaks the rule with.
fn offences(file: &str, text: &str) -> Vec<String> {
    let code = code(text);
    let mut reports = Vec::new();
    for module in modules(file, &code) {
        let module = module.as_str();
        if module != "windows" && !TOOLKIT.contains(&module) && !SHARED.contains(&module) {
            reports.push(format!("{file}: reaches into {module}"));
        }
    }
    // The windows' registry names them all, and so may a key or an option
    // that opens one.
    if file.starts_with("skinned") {
        let id = ["Window", "Id::"].concat();
        for (at, _) in code.match_indices(&id) {
            let window = name(&code[at + id.len()..]);
            // A variant is spelled as a type is; a constant or a method is not one.
            let variant = window.starts_with(|c: char| c.is_ascii_uppercase())
                && window.contains(|c: char| c.is_ascii_lowercase());
            if variant && !NAMED.contains(&(file, window)) {
                reports.push(format!("{file}: names the window {window}"));
            }
        }
    }
    reports
}

/// The toolkit's files that are not tests, from the crate's `src`.
fn files(root: &Path) -> Vec<PathBuf> {
    fn walk(folder: &Path, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(folder).into_iter().flatten() {
            let path = entry.unwrap().path();
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            if name == "tests" || name.ends_with("_tests") {
                continue;
            }
            if path.is_dir() {
                walk(&path, found);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                found.push(path);
            }
        }
    }
    let mut found = Vec::new();
    for module in TOOLKIT.into_iter().chain(["windows"]) {
        found.push(root.join(module).with_extension("rs"));
        walk(&root.join(module), &mut found);
    }
    found
}

#[test]
fn the_skin_toolkit_names_no_window_and_no_feature() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let files = files(&root);
    assert!(files.len() > 40, "only {} toolkit files", files.len());
    let mut reports = Vec::new();
    for path in files {
        let file = path.strip_prefix(&root).unwrap().to_string_lossy();
        let file = file.replace('\\', "/");
        let text = std::fs::read_to_string(&path).unwrap_or_else(|error| {
            panic!("{file}: {error}");
        });
        reports.extend(offences(&file, &text));
    }
    assert!(
        reports.is_empty(),
        "the toolkit asks the window (`SkinWindow`, in the window's own module) and names no \
         window and no feature; see docs/development.md:\n{}",
        reports.join("\n")
    );
}

#[test]
fn the_toolkit_rule_catches_a_named_window_and_a_feature_module() {
    let id = ["Window", "Id::"].concat();
    let none: [String; 0] = [];
    let named = format!("    if owner == {id}Loot {{\n");
    assert_eq!(offences("skinned/tree.rs", &named).len(), 1);
    let listed = format!("    if *id == {id}Map {{\n");
    assert_eq!(offences("skinned/looks.rs", &listed), none);
    assert_eq!(offences("skinned/tree.rs", &listed).len(), 1);
    for reached in [
        "    crate::guild::roster();\n",
        "use crate::{\n    clicks::{Clicks, Holds},\n    guild,\n};\n",
        "    super::super::guild::roster();\n",
        "#[cfg(test)]\nmod tests;\nuse crate::guild;\n",
    ] {
        assert_eq!(offences("windows/stack.rs", reached).len(), 1, "{reached}");
    }
    // Comments, tests, the toolkit itself, a window's constants and a module
    // of its own are no offence.
    for quiet in [
        format!("    // {id}Loot\n    crate::windows::frame();\n    {id}ALL\n"),
        "    // crate::guild\n    super::tree::draw();\n".to_owned(),
        "#[cfg(test)]\nmod tests {\n    use crate::guild;\n}\n".to_owned(),
        "#[cfg(test)]\nuse crate::guild;\n".to_owned(),
    ] {
        assert_eq!(offences("skinned/tree.rs", &quiet), none, "{quiet}");
    }
}
