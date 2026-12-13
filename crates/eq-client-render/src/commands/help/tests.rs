use super::*;
use eq_client_core::chat::Source;

fn text(lines: Vec<Said>) -> Vec<String> {
    lines.into_iter().map(|line| line.words.text).collect()
}

#[test]
fn all_five_help_categories_keep_their_independent_counts_and_order() {
    for (name, count) in [
        ("normal", 151),
        ("emote", 92),
        ("guild", 10),
        ("voice", 4),
        ("chat", 17),
    ] {
        let lines = lines(name, None);
        assert_eq!(lines.len(), count + 2, "{name}");
        assert_eq!(lines[1].words.text, "-".repeat(80));
        assert!(lines.iter().all(|line| line.message_type == Some(COLOUR)));
        assert!(
            lines
                .iter()
                .skip(2)
                .all(|line| line.words.text.starts_with("  "))
        );
    }
    let normal = text(lines("normal", None));
    assert_eq!(&normal[2..5], ["  /who", "  /consider", "  /feedback"]);
    assert_eq!(
        &normal[normal.len() - 2..],
        ["  /setstartcity", "  /changename"]
    );
    assert_eq!(normal.iter().filter(|line| *line == "  /quit").count(), 1);
}

#[test]
fn help_keeps_aliases_unsupported_names_and_visible_privileged_rows() {
    let normal = text(lines("normal", None));
    for name in [
        "/emote",
        ":",
        "/me",
        "/say",
        "'",
        "/tell",
        "/msg",
        "/send",
        "/gems",
        "/selfkill",
        "/adventure",
        "/petition",
        "/viewpetition",
        "/deletepetition",
    ] {
        assert!(normal.contains(&format!("  {name}")), "{name}");
    }
    let positions = ["/tell", "/msg", "/send"].map(|name| {
        normal
            .iter()
            .position(|line| line == &format!("  {name}"))
            .unwrap()
    });
    assert_eq!(
        positions,
        [positions[0], positions[0] + 1, positions[0] + 2]
    );
    assert_eq!(
        crate::commands::spelled("/msg Someone hello").as_deref(),
        Some("/tell Someone hello")
    );
    assert_eq!(crate::commands::spelled("/selfkill"), None);
    assert_eq!(crate::commands::spelled("/adventure"), None);
}

#[test]
fn selectors_use_complete_localized_names_and_usage_keeps_all_six_ids() {
    let messages = Messages::parse(
        "EQST0002\n0 0\n13120 ordinary\n13125 usage-A\n13126 usage-B\n13127 usage-C\n13128 usage-D\n13129 usage-E\n13130 usage-F\n",
    );
    assert_eq!(
        category("OrDiNaRy", Some(&messages)),
        Some(Category::Normal)
    );
    assert_eq!(category("normal", Some(&messages)), None);
    assert_eq!(category("EMOTE", Some(&messages)), Some(Category::Emote));
    for tail in [
        "",
        "norm",
        "normal extra",
        "normal ",
        "normal\t",
        "\"normal\"",
        "0",
        "5",
        "all",
        "unknown",
    ] {
        assert_eq!(
            text(lines(tail, Some(&messages))),
            [
                "usage-A", "usage-B", "usage-C", "usage-D", "usage-E", "usage-F"
            ],
            "{tail:?}"
        );
    }
}

#[test]
fn installed_display_spelling_does_not_rewrite_or_deduplicate_registry_names() {
    let messages = Messages::parse(
        "EQST0002\n0 0\n13131 synthetic heading\n13950 /localized-who\n13974 /one-name\n13975 /one-name\n13976 /one-name\n",
    );
    let listed = lines("normal", Some(&messages));
    assert_eq!(listed[0].words.text, "synthetic heading");
    assert_eq!(listed[0].source, Source::Official);
    assert_eq!(listed[2].words.text, "  /localized-who");
    assert_eq!(listed[2].source, Source::Official);
    assert_eq!(listed[3].source, Source::Client);
    assert_eq!(
        listed
            .iter()
            .filter(|line| line.words.text == "  /one-name")
            .count(),
        3
    );
    assert_eq!(
        crate::commands::resolve("who"),
        crate::commands::Resolved::Official("who")
    );
    assert_eq!(
        crate::commands::resolve("localized-who"),
        crate::commands::Resolved::Nothing
    );
}
