//! The rule that the skin toolkit names no window: the five toolkit files
//! draw what a skin describes and ask the window what each piece is
//! ([`super::SkinWindow`], through `WindowId::skin`), so a new window or a
//! new control in one changes its own module and not these files. The
//! lists here are what is left to move out; they shrink, and nothing is
//! added to them.

/// The toolkit's files, from the crate's `src`.
const TOOLKIT: [&str; 5] = [
    "skinned.rs",
    "skinned/tree.rs",
    "skinned/controls.rs",
    "skinned/bindings.rs",
    "skinned/presentation.rs",
];

/// Windows a toolkit file still names outside the skin file table: chat
/// windows, which have no module answer yet; the player window the others
/// are placed against; the Options window the toolkit's own button opens;
/// and the bazaar's item box.
const NAMED: [(&str, &str); 5] = [
    ("skinned.rs", "ChatGroup"),
    ("skinned.rs", "Player"),
    ("skinned.rs", "Options"),
    ("skinned/tree.rs", "ChatGroup"),
    ("skinned/controls.rs", "BazaarSearch"),
];

/// The crate's modules any toolkit file may use: the windows' registry, the
/// skin's art, text and list cells, input, the outbox, the session's state and
/// the generation rules table.
const SHARED: [&str; 18] = [
    "button_trace",
    "clicks",
    "controls_base",
    "generations",
    "keys",
    "list_cells",
    "local_settings",
    "motion",
    "online",
    "options",
    "outbox",
    "real_clock",
    "script",
    "sheets",
    "skin",
    "theme",
    "tooltip",
    "windows",
];

/// Feature modules a toolkit file still reaches into, for the facts its
/// labels, lists and drop-downs show (`Shows`, `Listing`, `Choosing`,
/// `Sets`). They leave with those lists.
const REACHED: [(&str, &[&str]); 4] = [
    (
        "skinned.rs",
        &[
            "abilities",
            "alarm",
            "breath",
            "character_select",
            "chat",
            "help",
            "hud",
            "map",
            "music_player",
            "report_windows",
            "spellbook",
            "story",
            "tips",
            "tracking",
        ],
    ),
    ("skinned/tree.rs", &["chat"]),
    (
        "skinned/controls.rs",
        &[
            "abilities",
            "bazaar",
            "chat",
            "contacts",
            "file_window",
            "guild",
            "hud",
            "inventory",
            "map",
            "music_player",
            "purchases",
            "raid",
            "report_windows",
            "skills",
            "story",
            "tracking",
            "trade",
            "training",
        ],
    ),
    (
        "skinned/presentation.rs",
        &[
            "breath",
            "coins",
            "combat",
            "give",
            "hud",
            "inventory",
            "speed",
            "spellbook",
            "trade",
            "training",
            "unconscious",
        ],
    ),
];

/// The code lines of a toolkit file, numbered from 1, without comments and
/// without the table of the skin's files, which lists every window.
fn code(text: &str) -> Vec<(usize, &str)> {
    let mut in_table = false;
    let mut lines = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.starts_with("fn source(id: WindowId)") {
            in_table = true;
        }
        if in_table {
            in_table = line != "}";
            continue;
        }
        let line = line.split("//").next().unwrap_or_default();
        lines.push((index + 1, line));
    }
    lines
}

/// The names that follow `prefix` in a line, each as far as it is a name.
fn after<'a>(line: &'a str, prefix: &str) -> Vec<&'a str> {
    line.match_indices(prefix)
        .map(|(at, _)| {
            let rest = &line[at + prefix.len()..];
            let end = rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .unwrap_or(rest.len());
            &rest[..end]
        })
        .collect()
}

/// What a toolkit file's text breaks the rule with.
fn offences(file: &str, text: &str) -> Vec<String> {
    let id = ["Window", "Id::"].concat();
    let reached = REACHED
        .iter()
        .find(|(name, _)| *name == file)
        .map_or(&[][..], |(_, modules)| *modules);
    let mut reports = Vec::new();
    for (number, line) in code(text) {
        for window in after(line, &id) {
            // A variant is spelled as a type is; a constant or a method is not one.
            let mut letters = window.chars();
            let variant = letters.next().is_some_and(|c| c.is_ascii_uppercase())
                && letters.next().is_some_and(|c| c.is_ascii_lowercase());
            if variant && !NAMED.contains(&(file, window)) {
                reports.push(format!("{file}:{number}: names the window {window}"));
            }
        }
        for module in after(line, "crate::") {
            // A module is spelled in lower case; the crate's own root types are not one.
            let named = module.starts_with(|c: char| c.is_ascii_lowercase());
            if named && !SHARED.contains(&module) && !reached.contains(&module) {
                reports.push(format!("{file}:{number}: reaches into {module}"));
            }
        }
    }
    reports
}

#[test]
fn the_skin_toolkit_names_no_window_and_no_new_feature() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut reports = Vec::new();
    for file in TOOLKIT {
        let text = std::fs::read_to_string(root.join(file)).unwrap();
        assert!(text.len() > 1_000, "{file} is not the toolkit file");
        reports.extend(offences(file, &text));
    }
    assert!(
        reports.is_empty(),
        "the skin toolkit asks the window (`SkinWindow`, in the window's own module) and names \
         none; see docs/development.md:\n{}",
        reports.join("\n")
    );
}

#[test]
fn the_toolkit_rule_catches_a_named_window_and_a_feature_module() {
    let id = ["Window", "Id::"].concat();
    let named = format!("    if owner == {id}Loot {{\n");
    assert_eq!(offences("skinned/tree.rs", &named).len(), 1);
    let listed = format!("    matches!(id, {id}ChatGroup(_))\n");
    assert_eq!(offences("skinned/tree.rs", &listed), [] as [String; 0]);
    assert_eq!(offences("skinned/bindings.rs", &listed).len(), 1);
    let reached = "    crate::guild::roster();\n";
    assert_eq!(offences("skinned/bindings.rs", reached).len(), 1);
    assert_eq!(offences("skinned/controls.rs", reached), [] as [String; 0]);
    // Comments, the windows' own registry and its constants are no offence.
    let quiet = format!("    // {id}Loot\n    crate::windows::frame();\n    {id}ALL\n");
    assert_eq!(offences("skinned/bindings.rs", &quiet), [] as [String; 0]);
}
