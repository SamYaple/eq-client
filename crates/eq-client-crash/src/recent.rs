//! The last half minute of the client's log, kept in memory, so a report
//! carries what led up to it even when no log file was written or the file
//! will be replaced by the next run's.
use std::{
    collections::VecDeque,
    io,
    sync::{Mutex, PoisonError, TryLockError},
    time::{Duration, Instant},
};
use tracing_subscriber::{Layer, fmt::MakeWriter, registry::LookupSpan};

/// How far back the kept log reaches from its newest line.
pub(crate) const SPAN: Duration = Duration::from_secs(30);

/// The most the kept log holds, so a flood of lines can't take memory.
const MOST_BYTES: usize = 4 * 1024 * 1024;

struct Lines {
    lines: VecDeque<(Instant, String)>,
    bytes: usize,
}

static RECENT: Mutex<Lines> = Mutex::new(Lines {
    lines: VecDeque::new(),
    bytes: 0,
});

impl Lines {
    /// Keeps `line`, then lets go of what is older than [`SPAN`] before it
    /// or past [`MOST_BYTES`]. The span is measured from the newest line, so
    /// a quiet stretch before a hang still leaves the half minute before it.
    fn push(&mut self, at: Instant, line: String) {
        self.bytes += line.len();
        self.lines.push_back((at, line));
        while let Some((first, line)) = self.lines.front() {
            if at.duration_since(*first) <= SPAN && self.bytes <= MOST_BYTES {
                break;
            }
            self.bytes -= line.len();
            self.lines.pop_front();
        }
    }

    fn text(&self) -> String {
        let mut text = String::with_capacity(self.bytes);
        for (_, line) in &self.lines {
            text.push_str(line);
        }
        text
    }
}

/// A layer that keeps the last 30 seconds of what the client logs, in the log
/// file's own format, with thread names.
pub fn layer<S>() -> impl Layer<S> + Send + Sync + 'static
where
    S: tracing::Subscriber + for<'a> LookupSpan<'a>,
{
    tracing_subscriber::fmt::layer()
        .with_ansi(false)
        .with_thread_names(true)
        .with_writer(Recent)
}

/// Gives each log line a buffer that joins the kept log when the line is
/// done.
struct Recent;

impl<'a> MakeWriter<'a> for Recent {
    type Writer = Line;

    fn make_writer(&'a self) -> Self::Writer {
        Line(Vec::new())
    }
}

/// One line being written.
struct Line(Vec<u8>);

impl io::Write for Line {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        if self.0.is_empty() {
            return;
        }
        let line = String::from_utf8_lossy(&self.0).into_owned();
        // A line is never lost to another thread's panic while it held the
        // log.
        RECENT
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Instant::now(), line);
    }
}

/// What the kept log holds now. A report waits a moment for a thread that
/// is adding a line, never forever: one stuck inside the log must not stop
/// the report that tells of it.
pub(crate) fn text() -> String {
    let deadline = Instant::now() + Duration::from_millis(500);
    loop {
        match RECENT.try_lock() {
            Ok(lines) => return lines.text(),
            Err(TryLockError::Poisoned(poisoned)) => return poisoned.into_inner().text(),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(TryLockError::WouldBlock) => {
                return "(The recent log was busy in another thread and could not be read.)\n"
                    .to_owned();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines() -> Lines {
        Lines {
            lines: VecDeque::new(),
            bytes: 0,
        }
    }

    #[test]
    fn keeps_the_half_minute_before_the_newest_line() {
        let start = Instant::now();
        let mut kept = lines();
        kept.push(start, "old\n".to_owned());
        kept.push(start + Duration::from_secs(10), "middle\n".to_owned());
        kept.push(start + Duration::from_secs(35), "new\n".to_owned());
        assert_eq!(kept.text(), "middle\nnew\n");
        assert_eq!(kept.bytes, "middle\nnew\n".len());
    }

    #[test]
    fn a_quiet_stretch_keeps_what_came_before_it() {
        let start = Instant::now();
        let mut kept = lines();
        kept.push(start, "before the quiet\n".to_owned());
        // Nothing is pushed for a long time; the line stays until a newer
        // one pushes it out.
        assert_eq!(kept.text(), "before the quiet\n");
    }

    #[test]
    fn a_flood_is_cut_to_the_byte_limit() {
        let start = Instant::now();
        let mut kept = lines();
        let line = "x".repeat(1024) + "\n";
        for _ in 0..(MOST_BYTES / line.len() + 10) {
            kept.push(start, line.clone());
        }
        assert!(kept.bytes <= MOST_BYTES);
        assert_eq!(kept.bytes, kept.lines.len() * line.len());
    }
}
