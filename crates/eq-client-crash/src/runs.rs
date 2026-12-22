//! Telling, at the next launch, that a run ended without a word.
//!
//! A crash in native code, a stack overflow, or the process being killed
//! runs none of the client's code, so nothing can be written as it
//! happens. Instead each run leaves a small file in the reports folder's
//! `.runs` while it runs and takes it away as it ends. A launch that finds
//! one whose process is gone writes a report from that run's log file.
use std::{
    fmt::Write as _,
    fs,
    io::{self, Read as _, Seek as _, SeekFrom},
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

use crate::report::{self, Kind, Log, Report};

/// How much of the end of an ended run's log a report carries.
const LOG_TAIL: u64 = 256 * 1024;

/// What a run's file says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Marker {
    pid: u32,
    /// The process's start, in seconds since 1970 as the system tells it,
    /// so a later process given the same id isn't taken for this one.
    start: u64,
    build: String,
    began: String,
    /// The run's log file, once it has one.
    log: Option<PathBuf>,
    /// A stall's report while the stall goes on.
    stalled: Option<PathBuf>,
}

impl Marker {
    fn text(&self) -> String {
        let mut text = format!(
            "pid={}\nstart={}\nbuild={}\nbegan={}\n",
            self.pid, self.start, self.build, self.began
        );
        if let Some(log) = &self.log {
            let _ = writeln!(text, "log={}", log.display());
        }
        if let Some(stalled) = &self.stalled {
            let _ = writeln!(text, "stalled={}", stalled.display());
        }
        text
    }

    fn read(text: &str) -> Option<Self> {
        let mut marker = Self::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            match key {
                "pid" => marker.pid = value.parse().ok()?,
                "start" => marker.start = value.parse().ok()?,
                "build" => value.clone_into(&mut marker.build),
                "began" => value.clone_into(&mut marker.began),
                "log" => marker.log = Some(PathBuf::from(value)),
                "stalled" => marker.stalled = Some(PathBuf::from(value)),
                _ => (),
            }
        }
        (marker.pid != 0).then_some(marker)
    }
}

/// This run's file and what it says.
static CURRENT: Mutex<Option<(PathBuf, Marker)>> = Mutex::new(None);

fn runs_folder() -> Option<PathBuf> {
    crate::reports().map(|reports| reports.directory.join(".runs"))
}

/// Changes this run's file, if it has one.
fn update(change: impl FnOnce(&mut Marker)) {
    let mut current = CURRENT.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((path, marker)) = current.as_mut() {
        change(marker);
        let _ = fs::write(path, marker.text());
    }
}

/// When the system says process `pid` started, if it is running.
fn start_of(pid: u32) -> Option<u64> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
    let mut system = System::new().ok()?;
    let pid = Pid::from_u32(pid);
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing(),
    );
    system.process(pid).map(sysinfo::Process::start_time)
}

/// The window's run, from just before its window opens until it ends. A
/// run that is never ended, because the process died, is reported by the
/// next launch.
#[derive(Debug)]
#[must_use = "a run that is dropped unended is reported as ended without a word"]
pub struct Run(());

impl Run {
    /// Leaves this run's file. None before [`crate::configure`], or where
    /// the file can't be written.
    pub fn begin() -> Option<Self> {
        let reports = crate::reports()?;
        let folder = runs_folder()?;
        let pid = std::process::id();
        let marker = Marker {
            pid,
            start: start_of(pid).unwrap_or_default(),
            build: reports.build.clone(),
            began: jiff::Timestamp::now()
                .strftime("%Y-%m-%d %H:%M:%S UTC")
                .to_string(),
            log: None,
            stalled: None,
        };
        let path = folder.join(format!("run-{pid}.txt"));
        if let Err(error) =
            fs::create_dir_all(&folder).and_then(|()| fs::write(&path, marker.text()))
        {
            eprintln!("Cannot note this run in {}: {error}", folder.display());
            return None;
        }
        *CURRENT.lock().unwrap_or_else(PoisonError::into_inner) = Some((path, marker));
        Some(Self(()))
    }

    /// Ends the run, however the window ended, panics included: they have
    /// reports of their own.
    pub fn end(self) {
        if let Some((path, _)) = CURRENT
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            let _ = fs::remove_file(path);
        }
    }
}

/// Notes the run's log file, so an unended run's report can carry its end.
pub fn note_log_file(path: &Path) {
    update(|marker| marker.log = Some(path.to_owned()));
}

/// Notes a stall's report while the stall lasts, so a run killed during it
/// adds to that report rather than writing another.
pub(crate) fn stalled(report: Option<&Path>) {
    update(|marker| marker.stalled = report.map(Path::to_owned));
}

/// Writes a report for each earlier run that ended without ending its
/// [`Run`]; a run killed during a stall it reported adds a line to that
/// report instead. Call before this run's log replaces the last one.
/// Returns the reports written.
pub fn report_unclean_ends() -> Vec<PathBuf> {
    let Some(folder) = runs_folder() else {
        return Vec::new();
    };
    let Ok(entries) = fs::read_dir(&folder) else {
        return Vec::new();
    };
    let mut written = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(marker) = fs::read_to_string(&path)
            .ok()
            .and_then(|text| Marker::read(&text))
        else {
            let _ = fs::remove_file(&path);
            continue;
        };
        if marker.pid == std::process::id()
            || start_of(marker.pid).is_some_and(|start| start == marker.start)
        {
            // Still running: another client on this PC.
            continue;
        }
        if let Some(stalled) = &marker.stalled {
            let _ = report::append(
                stalled,
                "The run ended while still stalled: it was closed or killed without drawing again.",
            );
        } else if let Some(report) = report_unclean_end(&marker) {
            written.push(report);
        }
        let _ = fs::remove_file(&path);
    }
    written
}

fn report_unclean_end(marker: &Marker) -> Option<PathBuf> {
    let mut facts = vec![
        ("Build of that run", marker.build.clone()),
        ("That run began", marker.began.clone()),
        ("Its process", marker.pid.to_string()),
    ];
    let mut local = Vec::new();
    let log = match &marker.log {
        Some(path) => {
            if let Some(modified) = fs::metadata(path)
                .and_then(|metadata| metadata.modified())
                .ok()
                .and_then(|time| jiff::Timestamp::try_from(time).ok())
            {
                facts.push((
                    "Its log last written",
                    modified.strftime("%Y-%m-%d %H:%M:%S UTC").to_string(),
                ));
            }
            local.push(("Where that run's log is", path.display().to_string()));
            tail(path)
                .unwrap_or_else(|error| format!("(Cannot read {}: {error}.)\n", path.display()))
        }
        None => "(That run had no log file.)\n".to_owned(),
    };
    report::write(Report {
        kind: Kind::UncleanEnd,
        title: format!("Client ended without a word (run began {})", marker.began),
        facts,
        sections: Vec::new(),
        local,
        log: Log::Given(log, "the end of that run's log file"),
        dump: false,
    })
}

/// The last [`LOG_TAIL`] bytes of a log, from the start of a line.
fn tail(path: &Path) -> io::Result<String> {
    let mut file = fs::File::open(path)?;
    let length = file.metadata()?.len();
    let from = length.saturating_sub(LOG_TAIL);
    file.seek(SeekFrom::Start(from))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    let text = String::from_utf8_lossy(&bytes);
    Ok(if from > 0 {
        text.split_once('\n')
            .map_or(text.as_ref(), |(_, rest)| rest)
            .to_owned()
    } else {
        text.into_owned()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_file_reads_back() {
        let marker = Marker {
            pid: 42,
            start: 1_700_000_000,
            build: "0.1.0 abc".to_owned(),
            began: "2026-12-18 16:00:00 UTC".to_owned(),
            log: Some(PathBuf::from("settings/eq-client.log")),
            stalled: Some(PathBuf::from("settings/crash-reports/x-window-stall")),
        };
        assert_eq!(Marker::read(&marker.text()), Some(marker));
        assert_eq!(Marker::read("nonsense"), None);
    }

    #[test]
    fn a_tail_starts_at_a_line() {
        let path = std::env::temp_dir().join(format!("eq-crash-tail-{}.log", std::process::id()));
        let line = "0123456789abcdef\n";
        let lines = usize::try_from(LOG_TAIL).unwrap() / line.len() + 50;
        fs::write(&path, line.repeat(lines)).unwrap();
        let tail = tail(&path).unwrap();
        assert!(tail.starts_with(line));
        assert!(tail.len() <= usize::try_from(LOG_TAIL).unwrap());
        fs::remove_file(path).unwrap();
    }
}
