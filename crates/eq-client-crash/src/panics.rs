//! A report for each panic: the message, where, the thread and the
//! backtrace. A panic at a place that already reported this run writes no
//! second one, so a panic caught and repeated can't fill the disk.
use std::{
    backtrace::Backtrace,
    collections::HashSet,
    panic::PanicHookInfo,
    sync::{Mutex, TryLockError},
};

use crate::report::{self, Kind, Log, Report};

static REPORTED: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// Writes a report of `panic`, for the client's panic hook. Logs where the
/// report went. Does nothing before [`crate::configure`].
pub fn report_panic(panic: &PanicHookInfo<'_>) {
    if crate::reports().is_none() {
        return;
    }
    let place = panic.location().map_or_else(
        || "an unknown place".to_owned(),
        |location| {
            format!(
                "{}:{}:{}",
                location.file(),
                location.line(),
                location.column()
            )
        },
    );
    // A panic while the set is held (a panic in here) only skips the check.
    let first = match REPORTED.try_lock() {
        Ok(mut reported) => reported.get_or_insert_default().insert(place.clone()),
        Err(TryLockError::Poisoned(poisoned)) => poisoned
            .into_inner()
            .get_or_insert_default()
            .insert(place.clone()),
        Err(TryLockError::WouldBlock) => true,
    };
    if !first {
        return;
    }
    let message = message(panic);
    let thread = std::thread::current();
    let thread = thread.name().unwrap_or("unnamed").to_owned();
    let backtrace = Backtrace::force_capture().to_string();
    let first_line = message.lines().next().unwrap_or_default();
    let Some(folder) = report::write(Report {
        kind: Kind::Panic,
        title: format!("Client panic: {first_line} ({})", short_place(&place)),
        facts: vec![("Where", place), ("Thread", thread)],
        sections: vec![("Message", message), ("Backtrace", backtrace)],
        log: Log::Recent,
        dump: true,
    }) else {
        return;
    };
    tracing::error!(report = %folder.display(), "Wrote a crash report");
    // Whatever the log does, the console says where the report is.
    eprintln!("Wrote a crash report to {}", folder.display());
}

fn message(panic: &PanicHookInfo<'_>) -> String {
    let payload = panic.payload();
    payload
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "(a panic without a message)".to_owned())
}

/// The file's name and line, without its folders.
fn short_place(place: &str) -> &str {
    place.rsplit(['/', '\\']).next().unwrap_or(place)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_shown_by_its_file() {
        assert_eq!(
            short_place("crates/eq-client-render/src/lib.rs:12:5"),
            "lib.rs:12:5"
        );
        assert_eq!(short_place("crates\\core\\src\\a.rs:1:1"), "a.rs:1:1");
        assert_eq!(short_place("an unknown place"), "an unknown place");
    }
}
