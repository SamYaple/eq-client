//! The watchdog: a thread of its own that writes a report when the window
//! stops drawing or the network thread stops reporting, and notes in the
//! report how long the stall lasted if it ends.
use std::{
    sync::{
        OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};

use crate::{
    Test,
    report::{self, Kind, Log, Report},
};

/// How long the window may go without drawing a frame before a report.
/// Windows itself calls a window "Not Responding" after five seconds; this
/// leaves room for a slow zone load.
pub const FRAME_STALL: Duration = Duration::from_secs(15);

/// How long the network thread may go without reporting, in a zone,
/// before a report. A zone session reports every 30 seconds however quiet
/// the zone is.
pub const NETWORK_STALL: Duration = Duration::from_secs(180);

/// The watchdog's pause between two looks.
const PAUSE: Duration = Duration::from_secs(1);

/// A pause that took this long means the PC slept in it: Windows' clock counts
/// that time, but no thread ran in it, so it says nothing about them.
const SLEPT: Duration = Duration::from_secs(5);

/// When a thread last showed it was alive, and whether it is watched.
struct Beat {
    /// Milliseconds after [`crate::started`], plus one; 0 before the first.
    last: AtomicU64,
    watched: AtomicBool,
}

impl Beat {
    const fn new() -> Self {
        Self {
            last: AtomicU64::new(0),
            watched: AtomicBool::new(false),
        }
    }

    fn beat(&self) {
        self.last.store(now(), Ordering::Release);
    }
}

/// The time as [`Beat::last`] holds it.
fn now() -> u64 {
    u64::try_from(crate::started().elapsed().as_millis())
        .unwrap_or(u64::MAX)
        .saturating_add(1)
}

static FRAME: Beat = Beat::new();
static NETWORK: Beat = Beat::new();

/// Tells the watchdog the window drew a frame. The window is watched from
/// its first frame on.
pub fn frame_drawn() {
    FRAME.beat();
    FRAME.watched.store(true, Ordering::Release);
    test_after_first_frames();
}

/// Tells the watchdog the network thread is alive: it handled an event.
pub fn network_alive() {
    NETWORK.beat();
}

/// Tells the watchdog whether the network thread is in a zone, where it
/// reports at least every 30 seconds and so is watched, or not, where it
/// can wait on the player as long as it likes.
pub fn network_in_zone(in_zone: bool) {
    NETWORK.beat();
    NETWORK.watched.store(in_zone, Ordering::Release);
}

/// One watched thread and its stall, if it is in one.
struct Watch {
    beat: &'static Beat,
    limit: Duration,
    kind: Kind,
    /// When the PC last woke, as [`Beat::last`]; 0 before it ever slept.
    woke: u64,
    /// The beat the stall began after, and its report.
    stall: Option<(u64, Option<std::path::PathBuf>)>,
}

impl Watch {
    fn check(&mut self, now: u64) {
        let last = self.beat.last.load(Ordering::Acquire);
        if !self.beat.watched.load(Ordering::Acquire) || last == 0 {
            self.end_stall(last, now);
            return;
        }
        if let Some((began_after, _)) = &self.stall {
            if *began_after != last {
                self.end_stall(last, now);
            }
            return;
        }
        let quiet = Duration::from_millis(now.saturating_sub(last.max(self.woke)));
        if quiet >= self.limit {
            let folder = report::write(stall_report(self.kind, quiet));
            if let Some(folder) = &folder {
                crate::runs::stalled(Some(folder));
                // The report is on disk before anything is logged: a thread
                // stuck inside the log must not stop it.
                tracing::error!(report = %folder.display(), "{}", stall_line(self.kind));
            }
            self.stall = Some((last, folder));
        }
    }

    /// Notes in the stall's report, if there was one, that it ended.
    fn end_stall(&mut self, last: u64, now: u64) {
        let Some((began_after, folder)) = self.stall.take() else {
            return;
        };
        let Some(folder) = folder else {
            return;
        };
        crate::runs::stalled(None);
        let line = ending(began_after, last, now);
        let _ = report::append(&folder, &line);
        tracing::warn!(report = %folder.display(), "{line}");
    }
}

/// Checks every watch after a [`PAUSE`] that began at `before`.
fn look(watches: &mut [Watch], before: u64, now: u64) {
    let slept = Duration::from_millis(now.saturating_sub(before)) >= SLEPT;
    for watch in watches {
        if slept {
            watch.woke = now;
        }
        watch.check(now);
    }
}

/// How a stall that began after the beat at `began_after` ended, with the
/// latest beat `last` at `now`. Only a beat after the stall shows the
/// thread alive again; without one, the watch ended first.
fn ending(began_after: u64, last: u64, now: u64) -> String {
    if last > began_after {
        format!(
            "The stall ended: the thread was alive again after {}.",
            report::duration(Duration::from_millis(last - began_after))
        )
    } else {
        format!(
            "The watch ended after {} with the thread still silent: it was no longer watched \
             (for the network thread, it left the zone).",
            report::duration(Duration::from_millis(now.saturating_sub(began_after)))
        )
    }
}

fn stall_line(kind: Kind) -> &'static str {
    match kind {
        Kind::NetworkStall => "The network thread has stopped reporting; wrote a hang report",
        _ => "The window has stopped drawing; wrote a hang report",
    }
}

fn stall_report(kind: Kind, quiet: Duration) -> Report {
    let (title, thread) = match kind {
        Kind::NetworkStall => ("Network thread stalled", "the session's thread"),
        _ => (
            "Window stopped drawing",
            "the window's frame: the main thread, named `main`, or a frame system it waits on",
        ),
    };
    Report {
        kind,
        title: format!("{title} for {}", report::duration(quiet)),
        facts: vec![
            ("Quiet for", report::duration(quiet)),
            ("Stuck thread", thread.to_owned()),
        ],
        sections: Vec::new(),
        local: Vec::new(),
        log: Log::Recent,
        dump: true,
    }
}

/// Starts the watchdog's thread. Only the first call starts one.
pub fn start() {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        let spawned = thread::Builder::new()
            .name("crash watchdog".to_owned())
            .spawn(|| {
                let mut watches = [
                    Watch {
                        beat: &FRAME,
                        limit: FRAME_STALL,
                        kind: Kind::WindowStall,
                        woke: 0,
                        stall: None,
                    },
                    Watch {
                        beat: &NETWORK,
                        limit: NETWORK_STALL,
                        kind: Kind::NetworkStall,
                        woke: 0,
                        stall: None,
                    },
                ];
                loop {
                    let before = now();
                    thread::sleep(PAUSE);
                    look(&mut watches, before, now());
                }
            });
        if let Err(error) = spawned {
            tracing::error!("Could not start the crash watchdog: {error}");
        }
    });
}

/// Runs a requested [`Test`] once the window has drawn for a few seconds.
fn test_after_first_frames() {
    static DONE: AtomicBool = AtomicBool::new(false);
    let Some(test) = crate::reports().and_then(|reports| reports.test) else {
        return;
    };
    if crate::started().elapsed() < Duration::from_secs(10) || DONE.swap(true, Ordering::AcqRel) {
        return;
    }
    tracing::warn!(?test, "Running the requested crash report test");
    match test {
        Test::Panic => panic!("crash report test: a deliberate panic"),
        Test::Hang => thread::sleep(FRAME_STALL + Duration::from_secs(10)),
        Test::Abort => std::process::abort(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unwatched_thread_never_stalls() {
        static QUIET: Beat = Beat::new();
        QUIET.last.store(1, Ordering::Release);
        let mut watch = Watch {
            beat: &QUIET,
            limit: Duration::from_secs(1),
            kind: Kind::NetworkStall,
            woke: 0,
            stall: None,
        };
        watch.check(1_000_000);
        assert!(watch.stall.is_none());
    }

    #[test]
    fn a_stall_ends_alive_only_after_a_new_beat() {
        assert_eq!(
            ending(1_000, 26_300, 27_000),
            "The stall ended: the thread was alive again after 25.3 s."
        );
        // Unwatched with no beat since: the watch ended, not the stall.
        assert!(
            ending(1_000, 1_000, 31_000)
                .starts_with("The watch ended after 30.0 s with the thread still silent")
        );
        assert!(ending(1_000, 0, 31_000).starts_with("The watch ended after 30.0 s"));
    }

    #[test]
    fn a_stall_ends_when_the_thread_beats_again() {
        static STUCK: Beat = Beat::new();
        STUCK.last.store(1_000, Ordering::Release);
        STUCK.watched.store(true, Ordering::Release);
        // No reports folder is configured in this test, so the stall is
        // noted with no report.
        let mut watch = Watch {
            beat: &STUCK,
            limit: Duration::from_secs(15),
            kind: Kind::WindowStall,
            woke: 0,
            stall: None,
        };
        watch.check(10_000);
        assert!(watch.stall.is_none(), "not yet past the limit");
        watch.check(16_001);
        assert_eq!(watch.stall.as_ref().map(|stall| stall.0), Some(1_000));
        watch.check(30_000);
        assert!(watch.stall.is_some(), "still stalled");
        STUCK.last.store(31_000, Ordering::Release);
        watch.check(31_500);
        assert!(watch.stall.is_none());
    }

    #[test]
    fn time_the_pc_slept_is_no_stall() {
        static ASLEEP: Beat = Beat::new();
        ASLEEP.last.store(1_000, Ordering::Release);
        ASLEEP.watched.store(true, Ordering::Release);
        let mut watches = [Watch {
            beat: &ASLEEP,
            limit: Duration::from_secs(15),
            kind: Kind::WindowStall,
            woke: 0,
            stall: None,
        }];
        let woke = 3_600_000;
        look(&mut watches, 1_500, woke);
        assert!(watches[0].stall.is_none(), "no frame yet after an hour");
        look(&mut watches, woke + 13_999, woke + 14_999);
        assert!(watches[0].stall.is_none(), "not yet past the limit");
        look(&mut watches, woke + 14_000, woke + 15_000);
        assert!(watches[0].stall.is_some(), "stuck since it woke");
    }
}
