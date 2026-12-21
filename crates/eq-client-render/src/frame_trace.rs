//! Optional wall-clock windows on the main app's schedule. A sample starts
//! in First and closes in the next First, including any intervening wait.
//! No stage owns the residual. In particular it is not a GPU measurement.

use crate::{Stage, bench::Figures};
use bevy::{
    prelude::*,
    tasks::{IoTaskPool, Task, TaskPool, block_on, poll_once},
};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    fs::File,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const CAPACITY: usize = 180;
const MAX_AUTO: u64 = 8;
const MAX_MANUAL: u64 = 4;
const COOLDOWN: Duration = Duration::from_secs(15);
pub(super) const STAGES: [(Stage, &str); 6] = [
    (Stage::Receive, "receive"),
    (Stage::Scene, "scene"),
    (Stage::Typing, "typing"),
    (Stage::Route, "route"),
    (Stage::Input, "input"),
    (Stage::Present, "present"),
];

#[derive(Clone, Copy)]
pub(super) enum Part {
    Stage(Stage),
    Limit,
    Log,
}

#[derive(Clone, Copy, Default)]
struct Span {
    begin: Option<Instant>,
    end: Option<Instant>,
}

impl Span {
    fn elapsed(self) -> Option<Duration> {
        self.end?.checked_duration_since(self.begin?)
    }
}

#[derive(Clone)]
struct Frame {
    number: u64,
    started: Instant,
    stages: [Span; STAGES.len()],
    limit: Span,
    log: Span,
}

fn micros(time: Duration) -> u64 {
    u64::try_from(time.as_micros()).unwrap_or(u64::MAX)
}

impl Frame {
    fn new(number: u64, started: Instant) -> Self {
        Self {
            number,
            started,
            stages: [Span::default(); STAGES.len()],
            limit: Span::default(),
            log: Span::default(),
        }
    }

    fn span(&mut self, part: Part) -> &mut Span {
        match part {
            Part::Stage(stage) => &mut self.stages[stage as usize],
            Part::Limit => &mut self.limit,
            Part::Log => &mut self.log,
        }
    }

    fn outside(&self, end: Instant) -> Option<Duration> {
        let mut last = self.started;
        let mut outside = Duration::ZERO;
        for (stage, _) in STAGES {
            let span = self.stages[stage as usize];
            outside += span.begin?.checked_duration_since(last)?;
            if span.end? < span.begin? {
                return None;
            }
            last = span.end?;
        }
        Some(outside + end.checked_duration_since(last)?)
    }

    fn json(&self, end: Instant) -> Value {
        let mut stages = json!({});
        for (stage, key) in STAGES {
            stages[key] = json!(self.stages[stage as usize].elapsed().map(micros));
        }
        // The two Last observers can overlap. Neither is subtracted from the
        // residual, which also contains trace overhead and the inter-frame gap.
        json!({
            "frame": self.number,
            "wall_us": micros(end.duration_since(self.started)),
            "stages_us": stages,
            "outside_stages_us": self.outside(end).map(micros),
            "last_windows_us": {
                "frame_limit": self.limit.elapsed().map(micros),
                "frame_log": self.log.elapsed().map(micros)
            },
            "gpu_us": null,
            "writer_us": null,
        })
    }
}

struct History {
    samples: VecDeque<(Frame, Instant)>,
    threshold: Option<Duration>,
    previous_auto: Option<Instant>,
    automatic: u64,
    manual: u64,
}

impl History {
    fn new(threshold: Option<Duration>) -> Self {
        Self {
            samples: VecDeque::with_capacity(CAPACITY),
            threshold,
            previous_auto: None,
            automatic: 0,
            manual: 0,
        }
    }

    fn push(&mut self, frame: Frame, end: Instant, manual: bool) -> Option<Snapshot> {
        if self.samples.len() == CAPACITY {
            self.samples.pop_front();
        }
        let elapsed = end.duration_since(frame.started);
        self.samples.push_back((frame, end));
        let trigger = if manual && self.manual < MAX_MANUAL {
            self.manual += 1;
            "manual"
        } else if self.automatic < MAX_AUTO
            && self.threshold.is_some_and(|limit| elapsed >= limit)
            && self
                .previous_auto
                .is_none_or(|last| end.duration_since(last) >= COOLDOWN)
        {
            self.previous_auto = Some(end);
            self.automatic += 1;
            "threshold"
        } else {
            return None;
        };
        Some(Snapshot {
            trigger,
            threshold: self.threshold,
            samples: self.samples.clone(),
        })
    }
}

struct Snapshot {
    trigger: &'static str,
    threshold: Option<Duration>,
    samples: VecDeque<(Frame, Instant)>,
}

impl Snapshot {
    fn json(&self) -> Value {
        let durations: Vec<_> = self
            .samples
            .iter()
            .map(|(frame, end)| end.duration_since(frame.started))
            .collect();
        let summary = Figures::of(&durations).map(|f| {
            json!({
                "frames": f.frames, "mean_ms": f.mean_ms, "p50_ms": f.p50_ms,
                "p95_ms": f.p95_ms, "p99_ms": f.p99_ms, "max_ms": f.max_ms
            })
        });
        let rows: Vec<_> = self
            .samples
            .iter()
            .map(|(frame, end)| frame.json(*end))
            .collect();
        json!({
            "schema": 1,
            "trigger": self.trigger,
            "threshold_us": self.threshold.map(micros),
            "scope": "First to First wall time. Last windows may overlap within outside_stages. GPU and writer cost unknown.",
            "summary": summary,
            "frames": rows,
        })
    }

    fn write(&self, file: &Path) -> io::Result<()> {
        let bytes = serde_json::to_vec(&self.json())?;
        File::create_new(file)?.write_all(&bytes)
    }
}

// Only ask the IO pool about a numbered marker. Never retrieve its contents,
// consume a user's file or perform a directory scan.
#[derive(Resource)]
struct Output {
    root: PathBuf,
    check: Option<Task<bool>>,
    last_poll: Option<Instant>,
}

impl Output {
    fn requested(&mut self, now: Instant, count: u64) -> bool {
        if count == MAX_MANUAL {
            return false;
        }
        if let Some(task) = &mut self.check {
            let Some(found) = block_on(poll_once(task)) else {
                return false;
            };
            self.check = None;
            return found;
        }
        if self
            .last_poll
            .is_none_or(|last| now.duration_since(last) >= Duration::from_millis(250))
        {
            self.last_poll = Some(now);
            let marker = self.root.join(format!("save-{}.flag", count + 1));
            self.check =
                Some(IoTaskPool::get_or_init(TaskPool::new).spawn(async move { marker.is_file() }));
        }
        false
    }

    fn save(&self, snapshot: Snapshot) -> Task<()> {
        let root = self.root.clone();
        IoTaskPool::get_or_init(TaskPool::new).spawn(async move {
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let name = format!("frames-{}-{stamp}.json", std::process::id());
            if let Err(error) = snapshot.write(&root.join(name)) {
                warn!("Frame trace save failed ({:?})", error.kind());
            }
        })
    }
}

#[derive(Resource)]
pub(super) struct Trace {
    current: Option<Frame>,
    history: History,
    #[cfg(test)]
    clock: Instant,
    #[cfg(not(test))]
    clock: fn() -> Instant,
}

impl Trace {
    fn now(&self) -> Instant {
        #[cfg(test)]
        {
            self.clock
        }
        #[cfg(not(test))]
        {
            (self.clock)()
        }
    }
}

fn first(mut trace: ResMut<Trace>, mut output: Option<ResMut<Output>>) {
    let now = trace.now();
    let number = trace.current.as_ref().map_or(1, |f| f.number + 1);
    let Some(frame) = trace.current.replace(Frame::new(number, now)) else {
        return;
    };
    let manual = output
        .as_mut()
        .is_some_and(|o| o.requested(now, trace.history.manual));
    if let Some(snapshot) = trace.history.push(frame, now, manual)
        && let Some(output) = output
    {
        output.save(snapshot).detach();
    }
}

pub(super) fn begin(part: Part) -> impl Fn(ResMut<Trace>) {
    move |mut trace| {
        let now = trace.now();
        if let Some(frame) = &mut trace.current {
            frame.span(part).begin = Some(now);
        }
    }
}

pub(super) fn end(part: Part) -> impl Fn(ResMut<Trace>) {
    move |mut trace| {
        let now = trace.now();
        if let Some(frame) = &mut trace.current {
            frame.span(part).end = Some(now);
        }
    }
}

pub(super) fn install(app: &mut App) {
    let Some(root) = std::env::var_os("EQ_FRAME_TRACE").filter(|path| !path.is_empty()) else {
        return;
    };
    let root = PathBuf::from(root);
    if !root.is_dir() {
        warn!("EQ_FRAME_TRACE needs an existing private directory");
        return;
    }
    let threshold = match std::env::var_os("EQ_FRAME_TRACE_MS") {
        None => Some(Duration::from_millis(50)),
        Some(value) => match value.to_str().and_then(|text| text.parse::<u64>().ok()) {
            Some(0) => None,
            Some(ms) => Some(Duration::from_millis(ms)),
            None => {
                warn!("EQ_FRAME_TRACE_MS needs a nonnegative integer");
                return;
            }
        },
    };
    observe(app, threshold);
    app.insert_resource(Output {
        root,
        check: None,
        last_poll: None,
    });
}

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Finished(Stage);

pub(super) fn observe(app: &mut App, threshold: Option<Duration>) {
    app.insert_resource(Trace {
        current: None,
        history: History::new(threshold),
        #[cfg(test)]
        clock: Instant::now(),
        #[cfg(not(test))]
        clock: Instant::now,
    })
    .add_systems(First, first);
    let mut previous = None;
    for (stage, _) in STAGES {
        // Observe existing edges without introducing new command flushes.
        let part = Part::Stage(stage);
        let mut open = begin(part).before_ignore_deferred(stage);
        if let Some(prior) = previous {
            open = open.after_ignore_deferred(Finished(prior));
        }
        app.add_systems(
            Update,
            (
                open,
                end(part)
                    .after_ignore_deferred(stage)
                    .in_set(Finished(stage)),
            ),
        );
        previous = Some(stage);
    }
}

#[cfg(test)]
pub(super) fn delay(mut trace: ResMut<Trace>) {
    trace.clock += Duration::from_millis(80);
}

#[cfg(test)]
pub(super) fn last(trace: &Trace) -> Value {
    let (frame, end) = trace.history.samples.back().unwrap();
    frame.json(*end)
}

#[cfg(test)]
mod tests;
