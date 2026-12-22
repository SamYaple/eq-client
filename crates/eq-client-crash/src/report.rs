//! Writing one report's folder.
use std::{
    fmt::Write as _,
    fs,
    io::{self, Write as _},
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};

/// What went wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Panic,
    WindowStall,
    NetworkStall,
    UncleanEnd,
}

impl Kind {
    const ALL: [Self; 4] = [
        Self::Panic,
        Self::WindowStall,
        Self::NetworkStall,
        Self::UncleanEnd,
    ];

    /// The end of the report folder's name.
    fn slug(self) -> &'static str {
        match self {
            Self::Panic => "panic",
            Self::WindowStall => "window-stall",
            Self::NetworkStall => "network-stall",
            Self::UncleanEnd => "unclean-end",
        }
    }

    fn what(self) -> &'static str {
        match self {
            Self::Panic => "The client panicked.",
            Self::WindowStall => "The window stopped drawing frames: its thread is stuck.",
            Self::NetworkStall => {
                "The network thread stopped reporting while in a zone, where it reports every 30 seconds."
            }
            Self::UncleanEnd => {
                "The client ended without writing a report or ending its run: a crash in native \
                 code, a stack overflow, or the process being killed or the PC losing power."
            }
        }
    }

    /// How many reports of this kind one run writes.
    fn most_per_run(self) -> usize {
        match self {
            Self::Panic => 5,
            Self::WindowStall | Self::NetworkStall => 3,
            Self::UncleanEnd => usize::MAX,
        }
    }

    fn index(self) -> usize {
        Self::ALL.iter().position(|kind| *kind == self).unwrap_or(0)
    }
}

static WRITTEN: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];

/// Where a report's log comes from.
pub(crate) enum Log {
    /// The last half minute of this run, kept in memory.
    Recent,
    /// Text from elsewhere, with what it is.
    Given(String, &'static str),
}

/// One report, before it is written.
///
/// `report.md` is filed as it stands, so everything but [`Self::local`] holds
/// only what the client itself worded: its own fixed text, times, counts and
/// [`source_place`]s. Text that can quote anything else (a file, a server's
/// words, a path on this PC) goes in [`Self::local`].
pub(crate) struct Report {
    pub(crate) kind: Kind,
    /// One line; it becomes the bead's title.
    pub(crate) title: String,
    /// Short facts, listed under the summary.
    pub(crate) facts: Vec<(&'static str, String)>,
    /// Longer text, each under its own heading in a code block.
    pub(crate) sections: Vec<(&'static str, String)>,
    /// What stays on this PC, in a file beside `report.md`.
    pub(crate) local: Vec<(&'static str, String)>,
    pub(crate) log: Log,
    /// Whether to write a minidump of this process.
    pub(crate) dump: bool,
}

/// Where the filing command can be pasted.
const COMMAND_SHELL: &str = if cfg!(windows) {
    "Paste it into PowerShell; it does not work in cmd.exe."
} else {
    "Paste it into a shell such as sh or bash."
};

/// The file that holds [`Report::local`].
const LOCAL_DETAILS: &str = "details-local.txt";

/// Writes `report` into a new folder in the reports folder and returns
/// the folder; none once the run has written as many of its kind as it
/// may, or when the folder can't be made.
pub(crate) fn write(mut report: Report) -> Option<PathBuf> {
    let reports = crate::reports()?;
    let count = &WRITTEN[report.kind.index()];
    if count.fetch_add(1, Ordering::AcqRel) >= report.kind.most_per_run() {
        return None;
    }
    let now = jiff::Timestamp::now();
    let folder = match new_folder(&reports.directory, &now, report.kind) {
        Ok(folder) => folder,
        Err(error) => {
            eprintln!(
                "Cannot make a crash report folder in {}: {error}",
                reports.directory.display()
            );
            return None;
        }
    };
    let dump = report
        .dump
        .then(|| crate::dump::write(&folder.join("minidump.dmp")));
    let (log, log_is) = match std::mem::replace(&mut report.log, Log::Recent) {
        Log::Recent => (
            crate::recent::text(),
            "the client's log for the last 30 seconds before this report",
        ),
        Log::Given(text, what) => (text, what),
    };
    let body = markdown(
        &report,
        &reports.build,
        &now,
        crate::started().elapsed(),
        log_is,
        dump.as_ref(),
    );
    let written = fs::write(folder.join("report.md"), body)
        .and_then(|()| match local_details(&report.local) {
            Some(details) => fs::write(folder.join(LOCAL_DETAILS), details),
            None => Ok(()),
        })
        .and_then(|()| fs::write(folder.join("recent-log.txt"), log))
        .and_then(|()| {
            fs::write(
                folder.join("bead-command.txt"),
                bead_command(&report.title, &folder),
            )
        });
    if let Err(error) = written {
        eprintln!(
            "Cannot write the crash report in {}: {error}",
            folder.display()
        );
    }
    Some(folder)
}

/// Adds a line at the end of a written report's `report.md`.
pub(crate) fn append(folder: &Path, line: &str) -> io::Result<()> {
    let mut file = fs::OpenOptions::new()
        .append(true)
        .open(folder.join("report.md"))?;
    writeln!(file, "\n{line}")
}

/// Makes the report's folder: the time in UTC and the kind, with a number
/// after it when a report of that kind already took the second.
fn new_folder(directory: &Path, now: &jiff::Timestamp, kind: Kind) -> io::Result<PathBuf> {
    fs::create_dir_all(directory)?;
    let stem = format!("{}-{}", now.strftime("%Y%m%dT%H%M%SZ"), kind.slug());
    for number in 1..100 {
        let name = if number == 1 {
            stem.clone()
        } else {
            format!("{stem}-{number}")
        };
        let folder = directory.join(name);
        match fs::create_dir(&folder) {
            Ok(()) => return Ok(folder),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::other("too many reports in the same second"))
}

fn markdown(
    report: &Report,
    build: &str,
    now: &jiff::Timestamp,
    running: Duration,
    log_is: &str,
    dump: Option<&Result<(), String>>,
) -> String {
    let mut text = String::new();
    let _ = writeln!(text, "# {}\n", one_line(&report.title));
    let _ = writeln!(
        text,
        "{} This report was written by the client on this PC; nothing was sent anywhere.\n",
        report.kind.what()
    );
    let local = jiff::Zoned::now()
        .strftime("%Y-%m-%d %H:%M:%S %Z")
        .to_string();
    let _ = writeln!(
        text,
        "- When: {} ({local})",
        now.strftime("%Y-%m-%d %H:%M:%S UTC")
    );
    if report.kind != Kind::UncleanEnd {
        let _ = writeln!(text, "- Build: {build}");
        let _ = writeln!(text, "- Running for: {}", duration(running));
        let _ = writeln!(text, "- Process: {}", std::process::id());
    }
    if let Ok(system) = sysinfo::System::long_os_version() {
        let _ = writeln!(text, "- System: {system}");
    }
    for (name, value) in &report.facts {
        let _ = writeln!(text, "- {name}: {value}");
    }
    for (heading, body) in &report.sections {
        let _ = writeln!(text, "\n## {heading}\n\n```text\n{}\n```", body.trim_end());
    }
    let _ = writeln!(text, "\n## Files\n");
    let _ = writeln!(
        text,
        "- `recent-log.txt`: {log_is}. It can hold character, zone and server names, and folder paths."
    );
    let _ = writeln!(
        text,
        "- `bead-command.txt`: the command that files this report. {COMMAND_SHELL}"
    );
    if !report.local.is_empty() {
        let names: Vec<_> = report.local.iter().map(|(name, _)| *name).collect();
        let _ = writeln!(
            text,
            "- `{LOCAL_DETAILS}`: {}. Kept out of this report because it can hold names and \
             paths from this PC.",
            names.join(", ")
        );
    }
    match dump {
        Some(Ok(())) => {
            let _ = writeln!(
                text,
                "- `minidump.dmp`: every thread's stack when this report was written. Open it \
                 in WinDbg or Visual Studio with `eq_client.pdb` from the same build. It can \
                 hold names and passwords, so don't post it; send it only to a developer."
            );
        }
        Some(Err(error)) => {
            let _ = writeln!(text, "- No minidump: {error}.");
        }
        None => (),
    }
    text
}

/// The text of [`LOCAL_DETAILS`]; none when there is nothing for it.
fn local_details(local: &[(&'static str, String)]) -> Option<String> {
    let mut text = String::new();
    for (name, value) in local {
        let _ = writeln!(text, "{name}:\n{}\n", value.trim_end());
    }
    (!text.is_empty()).then_some(text)
}

/// Where a source file is, from its package on: `crates/<name>/src/...` for
/// the client and the Rust library, the package's own folder for a
/// dependency, and the file's name alone anywhere else. What comes before
/// names folders of the PC that built the client.
pub(crate) fn source_place(path: &str) -> String {
    let parts: Vec<&str> = path.split(['/', '\\']).collect();
    let after = |folders: [&str; 2]| {
        parts
            .windows(2)
            .rposition(|pair| pair == folders)
            .map(|at| at + 2)
    };
    let from = after(["registry", "src"])
        // The registry's own folder comes first.
        .map(|at| at + 1)
        .or_else(|| after(["git", "checkouts"]))
        .or_else(|| {
            parts.windows(3).rposition(|folders| {
                matches!(folders[0], "crates" | "apps" | "library")
                    && matches!(folders[2], "src" | "tests")
            })
        })
        .filter(|from| *from < parts.len())
        .unwrap_or(parts.len() - 1);
    parts[from..].join("/")
}

/// A backtrace with each `at <file>:<line>:<column>` line's file as
/// [`source_place`] gives it.
pub(crate) fn backtrace_places(backtrace: &str) -> String {
    let mut text = String::with_capacity(backtrace.len());
    for line in backtrace.lines() {
        match line.split_once("at ") {
            Some((indent, path)) if indent.trim().is_empty() => {
                let _ = writeln!(text, "{indent}at {}", source_place(path));
            }
            _ => {
                let _ = writeln!(text, "{line}");
            }
        }
    }
    text
}

/// The command that files the report as a bead, for `PowerShell` on Windows
/// and a POSIX shell elsewhere. Run it through the project's `bd` wrapper
/// where there is one.
fn bead_command(title: &str, folder: &Path) -> String {
    let quoted = if cfg!(windows) {
        powershell_quoted
    } else {
        posix_quoted
    };
    // Windows PowerShell passes a double quote inside an argument on
    // unescaped, which ends the argument there.
    let title = one_line(title).replace('"', "'");
    format!(
        "bd create --title {} --type bug --priority 1 --labels area:crash --body-file {}\n",
        quoted(&title),
        quoted(&folder.join("report.md").display().to_string())
    )
}

/// `text` as one argument that `PowerShell` takes as it stands. It ends a
/// single-quoted string at a curly single quote too, and reads any of them
/// doubled as itself.
fn powershell_quoted(text: &str) -> String {
    let mut quoted = String::from("'");
    for letter in text.chars() {
        quoted.push(letter);
        if matches!(letter, '\'' | '\u{2018}'..='\u{201b}') {
            quoted.push(letter);
        }
    }
    quoted.push('\'');
    quoted
}

/// `text` as one argument that a POSIX shell takes as it stands.
fn posix_quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// A title on one line, cut to a length a list can show.
fn one_line(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default().trim();
    let mut cut: String = line.chars().take(120).collect();
    if cut.len() < line.len() {
        cut.push_str("...");
    }
    cut
}

/// A length of time as people read it: `2 h 05 min 09 s`.
pub(crate) fn duration(length: Duration) -> String {
    let seconds = length.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours} h {minutes:02} min {seconds:02} s")
    } else if minutes > 0 {
        format!("{minutes} min {seconds:02} s")
    } else {
        format!("{:.1} s", length.as_secs_f32())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_read_as_people_say_them() {
        assert_eq!(duration(Duration::from_millis(15_250)), "15.2 s");
        assert_eq!(duration(Duration::from_secs(125)), "2 min 05 s");
        assert_eq!(duration(Duration::from_secs(7509)), "2 h 05 min 09 s");
    }

    #[test]
    fn a_title_is_one_short_line() {
        assert_eq!(one_line("first\nsecond"), "first");
        let long = "x".repeat(200);
        assert_eq!(one_line(&long).chars().count(), 123);
    }

    #[test]
    fn quoting_leaves_a_shell_nothing_to_run() {
        let text = "it's $(calc) `calc` \u{2019}; calc; \u{2018}";
        assert_eq!(
            powershell_quoted(text),
            "'it''s $(calc) `calc` \u{2019}\u{2019}; calc; \u{2018}\u{2018}'"
        );
        assert_eq!(
            posix_quoted(text),
            "'it'\\''s $(calc) `calc` \u{2019}; calc; \u{2018}'"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_shell_reads_the_bead_command_back() {
        let title = "Client panic: $(echo run) `echo run` it's \\ $HOME; echo run";
        let folder = Path::new("reports $(echo run)/it's `echo run`");
        let script = format!(
            "bd() {{ printf '%s\\n' \"$@\"; }}\n{}",
            bead_command(title, folder)
        );
        let output = std::process::Command::new("sh")
            .args(["-c", &script])
            .output()
            .unwrap();
        let read = String::from_utf8(output.stdout).unwrap();
        let body = folder.join("report.md");
        assert_eq!(
            read.lines().collect::<Vec<_>>(),
            [
                "create",
                "--title",
                title,
                "--type",
                "bug",
                "--priority",
                "1",
                "--labels",
                "area:crash",
                "--body-file",
                body.to_str().unwrap(),
            ]
        );
    }

    #[test]
    fn a_source_place_names_no_folder_of_the_pc_that_built_it() {
        for (path, place) in [
            (
                r"C:\Users\someone\wt\task\crates\eq-client-core\src\a.rs:1:2",
                "crates/eq-client-core/src/a.rs:1:2",
            ),
            (
                "/home/someone/apps/eq-client/apps/eq-client/src/main.rs:3:4",
                "apps/eq-client/src/main.rs:3:4",
            ),
            (
                r"C:\Users\someone\.cargo\registry\src\index.crates.io-1949\bevy_ecs-0.1.0\src\b.rs",
                "bevy_ecs-0.1.0/src/b.rs",
            ),
            (
                "/home/someone/.cargo/git/checkouts/libeq-12ab/34cd/crates/libeq_pfs/src/c.rs",
                "libeq-12ab/34cd/crates/libeq_pfs/src/c.rs",
            ),
            (
                "/rustc/b940084d/library/core/src/result.rs",
                "library/core/src/result.rs",
            ),
            (
                r"C:\Users\someone\target\debug\build\x\out\made.rs",
                "made.rs",
            ),
            ("./someone/src/d.rs", "d.rs"),
            ("e.rs", "e.rs"),
        ] {
            assert_eq!(source_place(path), place);
        }
    }

    #[test]
    fn a_backtrace_keeps_its_functions_and_shortens_its_files() {
        let backtrace = "   0: look at me\n             at /home/someone/x/crates/a/src/b.rs:1:2\n   1: <unknown>\n";
        assert_eq!(
            backtrace_places(backtrace),
            "   0: look at me\n             at crates/a/src/b.rs:1:2\n   1: <unknown>\n"
        );
    }

    #[test]
    fn a_second_report_in_the_same_second_gets_its_own_folder() {
        let directory =
            std::env::temp_dir().join(format!("eq-crash-folders-{}", std::process::id()));
        let now = jiff::Timestamp::now();
        let first = new_folder(&directory, &now, Kind::Panic).unwrap();
        let second = new_folder(&directory, &now, Kind::Panic).unwrap();
        assert_ne!(first, second);
        assert!(second.to_string_lossy().ends_with("-panic-2"));
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn the_report_reads_as_a_bead_body() {
        let report = Report {
            kind: Kind::WindowStall,
            title: "Window stalled for 15 s".to_owned(),
            facts: vec![("Stalled for", "15.0 s".to_owned())],
            sections: vec![("Backtrace", "frame 0\nframe 1\n".to_owned())],
            local: Vec::new(),
            log: Log::Recent,
            dump: false,
        };
        let text = markdown(
            &report,
            "0.1.0 test",
            &jiff::Timestamp::now(),
            Duration::from_secs(61),
            "the log",
            Some(&Err("minidumps are written on Windows only".to_owned())),
        );
        assert!(text.starts_with("# Window stalled for 15 s\n\nThe window stopped drawing"));
        assert!(text.contains("- Build: 0.1.0 test\n"));
        assert!(text.contains("- Running for: 1 min 01 s\n"));
        assert!(text.contains("- Stalled for: 15.0 s\n"));
        assert!(text.contains("## Backtrace\n\n```text\nframe 0\nframe 1\n```"));
        assert!(text.contains("- No minidump: minidumps are written on Windows only."));
        assert!(!text.contains(LOCAL_DETAILS));
    }
}
