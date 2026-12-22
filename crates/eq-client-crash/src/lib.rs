//! Crash and hang reports: what the client leaves behind on this PC when it
//! panics, stops drawing, loses its network thread or ends without a word,
//! so that each can become a bead. Nothing is sent anywhere.
//!
//! Each report is a folder of its own under the settings folder's
//! `crash-reports`, named for the time and the kind of trouble:
//!
//! - `report.md`: a title line, then what happened, the build, how long the
//!   client had run and, for a panic, where and the backtrace. It is written
//!   to be a bead's body as it stands, so it holds only what the client
//!   itself worded and no path on this PC.
//! - `details-local.txt`, when there is something for it: what stays on this
//!   PC, such as a panic's message that quotes a file or a server.
//! - `recent-log.txt`: the client's log for the last 30 seconds before the
//!   report, kept in memory as the client runs.
//! - `minidump.dmp`, on Windows: every thread's stack at the moment of the
//!   report, for a debugger and the same build's `eq_client.pdb`.
//! - `bead-command.txt`: the one line that files `report.md` as a bead.
//!
//! Four things write reports:
//!
//! - a panic, through [`report_panic`] in the client's panic hook;
//! - the watchdog ([`start_watchdog`]), when the window draws no frame for
//!   [`FRAME_STALL`], or the network thread, in a zone, says nothing for
//!   [`NETWORK_STALL`];
//! - the next launch ([`report_unclean_ends`]), when a run ended without
//!   ending its [`Run`]: a crash in native code, a stack overflow, or the
//!   process being killed, none of which runs any of the client's code.
//!
//! One run writes at most a few reports of each kind, so nothing that
//! repeats can fill the disk.

mod dump;
mod panics;
mod recent;
mod report;
mod runs;
mod watchdog;

use std::{
    path::{Path, PathBuf},
    sync::OnceLock,
    time::Instant,
};

pub use panics::report_panic;
pub use recent::layer as recent_log_layer;
pub use runs::{Run, is_build, note_log_file, report_unclean_ends};
pub use watchdog::{
    FRAME_STALL, NETWORK_STALL, frame_drawn, network_alive, network_in_zone,
    start as start_watchdog,
};

/// The folder under the settings folder that holds the reports.
pub const FOLDER: &str = "crash-reports";

/// A deliberate failure, for checking that reports are written: a hidden
/// command-line switch asks for one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Test {
    /// Panic in a frame system once the window has drawn for a few seconds.
    Panic,
    /// Hold up a frame for longer than [`FRAME_STALL`], once.
    Hang,
    /// End the process at once, as a crash in native code would.
    Abort,
}

/// Where reports go and what they say about the build.
#[derive(Debug)]
struct Reports {
    directory: PathBuf,
    build: String,
    test: Option<Test>,
}

static REPORTS: OnceLock<Reports> = OnceLock::new();

/// When the process started, as near as the client can tell: the first
/// time anything here asked.
fn started() -> Instant {
    static STARTED: OnceLock<Instant> = OnceLock::new();
    *STARTED.get_or_init(Instant::now)
}

/// Starts writing reports into `settings_directory`'s [`FOLDER`], naming
/// `build` in each. Only the first call counts. Until it, a panic is only
/// logged.
pub fn configure(settings_directory: &Path, build: &str, test: Option<Test>) {
    started();
    let _ = REPORTS.set(Reports {
        directory: settings_directory.join(FOLDER),
        build: build.to_owned(),
        test,
    });
}

fn reports() -> Option<&'static Reports> {
    REPORTS.get()
}
