//! Failures that end a run before its window opens.

use std::fmt::Display;

/// Options of runs that programs start or that end by themselves. Nobody may
/// be there to close a message box, so these runs never show one. Add every
/// new option of that kind here: no test can tell that one is missing.
#[cfg(any(windows, test))]
const UNATTENDED: [&str; 9] = [
    "--bench",
    "--crash-test",
    "--gap-report",
    "--inspect-only",
    "--online",
    "--screenshot",
    "--script",
    "--script-control",
    "--session-seconds",
];

/// Ends the run with `status`, giving the reason where the player can see it.
pub(crate) fn end(status: i32, reason: impl Display) -> ! {
    eprintln!("error: {reason}");
    show(&reason.to_string());
    std::process::exit(status)
}

/// Shows the reason in a message box if it can't be seen printed: on Windows,
/// when the client was double-clicked rather than started from a terminal or
/// a program that reads its output.
pub(crate) fn show(reason: &str) {
    #[cfg(windows)]
    if attended(std::env::args_os().skip(1)) && crate::console::output_is_lost() {
        crate::console::show_error(&sentence(reason));
    }
    #[cfg(not(windows))]
    let _ = reason;
}

/// Whether a player started a run with these arguments.
#[cfg(any(windows, test))]
fn attended(arguments: impl Iterator<Item = std::ffi::OsString>) -> bool {
    !arguments
        .filter_map(|argument| argument.into_string().ok())
        .any(|argument| {
            let option = argument.split('=').next().unwrap_or_default();
            UNATTENDED.contains(&option)
        })
}

/// A printed reason as the box shows it, without the label printed before it.
#[cfg(any(windows, test))]
fn sentence(reason: &str) -> String {
    let reason = reason.trim();
    let mut letters = reason.strip_prefix("error: ").unwrap_or(reason).chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::{UNATTENDED, attended, sentence};

    fn started_with(arguments: &[&str]) -> bool {
        attended(arguments.iter().map(Into::into))
    }

    #[test]
    fn only_a_players_start_shows_a_box() {
        assert!(started_with(&[]));
        assert!(started_with(&[
            "--eq-dir",
            "D:/EverQuest",
            "--script-editor"
        ]));
        for option in UNATTENDED {
            assert!(!started_with(&["--zone", "gfaydark", option, "value"]));
            assert!(!started_with(&[&format!("{option}=value")]));
        }
    }

    #[test]
    fn every_unattended_option_exists() {
        let command = crate::Arguments::command();
        for option in UNATTENDED {
            assert!(
                command
                    .get_arguments()
                    .any(|argument| argument.get_long() == option.strip_prefix("--")),
                "{option}"
            );
        }
    }

    #[test]
    fn a_box_holds_a_sentence() {
        assert_eq!(sentence("no such zone"), "No such zone");
        assert_eq!(sentence("error: bad option\n\n"), "Bad option");
        assert_eq!(sentence(""), "");
    }
}
