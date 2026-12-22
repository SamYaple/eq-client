//! The console window Windows opens for the client when it isn't started from
//! a terminal.
//!
//! The client is a console program, so that a shell waits for it, shows its
//! output and gets its exit status. Its manifest (`windows_version.rs`) keeps
//! Windows 11 24H2 and later from opening a console for it; earlier versions
//! open one before the client's first line runs, and it is closed here.

use std::{
    io::{self, IsTerminal},
    os::windows::io::AsRawHandle,
    sync::atomic::{AtomicBool, Ordering},
};

use stdio_override::{StderrOverride, StdinOverride, StdoutOverride};
use winsafe::{
    FreeConsole, GetCurrentProcessId, HPROCESSLIST, HWND,
    co::{MB, TH32CS},
    prelude::*,
};

/// Whether both output streams went to a console closed here.
static CLOSED_OUTPUT: AtomicBool = AtomicBool::new(false);

/// Closes the console if Windows opened it for this run alone. A terminal the
/// client was started from stays, and so does output redirected to a file or
/// a pipe.
pub(crate) fn close_own() {
    let shown = io::stdout().is_terminal() && io::stderr().is_terminal();
    // A console that can't be closed is only an extra window.
    if has_own() && release_streams().is_ok() && FreeConsole().is_ok() {
        CLOSED_OUTPUT.store(shown, Ordering::Relaxed);
    }
}

/// Whether nothing the client prints can be seen or read: Windows gave it no
/// output streams, or their console is closed.
pub(crate) fn output_is_lost() -> bool {
    CLOSED_OUTPUT.load(Ordering::Relaxed)
        || (io::stdout().as_raw_handle().is_null() && io::stderr().as_raw_handle().is_null())
}

/// Shows why the client could not start, until the player closes the box.
pub(crate) fn show_error(reason: &str) {
    let text = format!("The client could not start.\n\n{reason}");
    // Without a desktop to show it on, the exit status still tells.
    let _ = HWND::NULL.MessageBox(
        &text,
        "Marginal Advantage",
        MB::ICONERROR | MB::SETFOREGROUND,
    );
}

/// Whether Windows opened a console for this process: its host then runs as
/// this process's child, where a terminal's belongs to the terminal.
fn has_own() -> bool {
    let this = GetCurrentProcessId();
    HPROCESSLIST::CreateToolhelp32Snapshot(TH32CS::SNAPPROCESS, None).is_ok_and(|mut processes| {
        processes.iter_processes().flatten().any(|process| {
            process.th32ParentProcessID == this
                && process.szExeFile().eq_ignore_ascii_case("conhost.exe")
        })
    })
}

/// Points the standard streams that use the console at the null device.
/// Closing the console closes their handles but leaves the old numbers in
/// place: the next file opened can get one, and then receives what the client
/// prints, and no other program can be started while one is invalid.
fn release_streams() -> io::Result<()> {
    const NULL: &str = "NUL";
    // Forgotten, so that no stream is put back.
    if io::stdin().is_terminal() {
        std::mem::forget(StdinOverride::from_file(NULL)?);
    }
    if io::stdout().is_terminal() {
        std::mem::forget(StdoutOverride::from_file(NULL)?);
    }
    if io::stderr().is_terminal() {
        std::mem::forget(StderrOverride::from_file(NULL)?);
    }
    Ok(())
}
