//! Observable run state and requests shared by the script driver and its UI.

use std::{collections::VecDeque, sync::Arc, time::Duration};

use bevy_ecs::resource::Resource;

const HISTORY_LIMIT: usize = 64;

/// What the script executor is doing, independent of its diagnostic log.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// No scenario has run in this client yet.
    #[default]
    Idle,
    /// Executing an action or waiting for its expected result.
    Running,
    /// Waiting for the player to let go of the keyboard and mouse.
    WaitingForInput,
    /// Finishing the current action before pausing.
    Pausing,
    /// Paused between actions, with no synthetic input held.
    Paused,
    /// Waiting for complete lines appended to a followed script file.
    Following,
    /// Every queued action finished.
    Completed,
    /// The user stopped execution.
    Stopped,
    /// An action or runtime constraint stopped execution.
    Failed,
}

impl Phase {
    /// Whether a run still owns the executor, including a paused run.
    #[must_use]
    pub const fn active(self) -> bool {
        matches!(
            self,
            Self::Running | Self::WaitingForInput | Self::Pausing | Self::Paused | Self::Following
        )
    }
}

/// An entry in the bounded execution history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunEvent {
    /// One-based source line, absent for callers supplying actions without source.
    pub line: Option<usize>,
    /// The event's description; it never includes environment credentials.
    pub message: String,
}

/// Presentation snapshot for the structured interpreter's last branch, active
/// loops, and initialized bindings. The driver remains the source of action progress.
#[derive(Clone, Debug, Default)]
pub struct FlowStatus {
    /// Statements the interpreter has executed in this run.
    pub statements: usize,
    /// The last `if` or `elif` decided: its line and whether it was taken.
    pub branch: Option<(usize, bool)>,
    /// Each loop in progress, outermost first: its line, the iteration it
    /// is on and its limit, if it has one.
    pub loops: Vec<(usize, u64, Option<u64>)>,
    /// Each set variable as the state panel shows it: the running call's
    /// first, then the globals.
    pub variables: Vec<String>,
    /// Each call in progress, outermost first: its function and the line
    /// it has reached.
    pub calls: Vec<(String, usize)>,
}

impl FlowStatus {
    /// Statements the interpreter has executed in this run.
    #[must_use]
    pub const fn statements(&self) -> usize {
        self.statements
    }

    /// The last `if` or `elif` decided: its line and whether it was taken.
    #[must_use]
    pub const fn branch(&self) -> Option<(usize, bool)> {
        self.branch
    }

    /// Each loop in progress, outermost first: its line, the iteration it
    /// is on and its limit, if it has one.
    #[must_use]
    pub fn loops(&self) -> &[(usize, u64, Option<u64>)] {
        &self.loops
    }

    /// Each set variable as the state panel shows it.
    #[must_use]
    pub fn variables(&self) -> &[String] {
        &self.variables
    }

    /// Each call in progress, outermost first: its function and the line
    /// it has reached.
    #[must_use]
    pub fn calls(&self) -> &[(String, usize)] {
        &self.calls
    }
}

/// A world identity the caller of a run names, checked before every driver
/// turn: the admission and the zone the run was started for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpectedWorld {
    /// The admission the run was started in.
    pub admission_id: u64,
    /// The zone the run was started in, by its short name.
    pub zone: String,
}

impl ExpectedWorld {
    /// Why a run for this world may not go on in the world `observed` now,
    /// or none when they are the same.
    #[must_use]
    pub fn refused_by(&self, observed: Option<&Self>) -> Option<String> {
        if observed == Some(self) {
            return None;
        }
        let actual = observed.map_or_else(
            || "no connected admission outside a zone transfer".to_owned(),
            |actual| format!("admission {} in zone {}", actual.admission_id, actual.zone),
        );
        Some(format!(
            "World scope refused: expected admission {} in zone {}; observed {actual}. Read status and explicitly start a new run for the intended world.",
            self.admission_id, self.zone
        ))
    }
}

/// The latest run's source, progress and result, retained after execution ends.
#[derive(Clone, Debug, Default, Resource)]
pub struct RunStatus {
    /// The world the caller started the run for, when it named one.
    pub expected_world: Option<ExpectedWorld>,
    /// Whether the run ended because the world was no longer that one.
    pub scope_refused: bool,
    /// Stable for this execution, even when follow mode extends its source.
    pub identity: Arc<()>,
    /// The immutable source snapshot used by this run.
    pub source: Arc<str>,
    /// What the executor is doing.
    pub phase: Phase,
    /// The one-based source line of the step in progress or last begun.
    pub line: Option<usize>,
    /// Steps begun so far.
    pub started_steps: usize,
    /// Steps finished so far.
    pub completed_steps: usize,
    /// Steps queued for the run; none for a program with control flow.
    pub total: usize,
    /// The interpreter's state, for a program with control flow.
    pub flow: Option<FlowStatus>,
    /// Time spent in the run, excluding explicit pauses between actions.
    pub elapsed: Duration,
    /// The run length the player chose for this run.
    pub length: super::RunLength,
    /// Recent execution events, oldest first.
    pub events: VecDeque<RunEvent>,
    /// Counts the events recorded, so a view can tell when to redraw.
    pub revision: u64,
    /// An immediate action also stays active until the next frame settles it.
    pub step_pending: bool,
    /// Lines this run pauses before, every time they are reached.
    pub breakpoints: Arc<std::collections::BTreeSet<usize>>,
}

impl RunStatus {
    /// A run paused at `line` of `source`, for the editor's tests.
    #[cfg(any(test, feature = "testing"))]
    pub fn paused_at(source: &str, line: usize) -> Self {
        Self {
            source: source.into(),
            phase: Phase::Paused,
            line: Some(line),
            ..Self::default()
        }
    }

    /// A run that ended in `phase`, for other systems' tests.
    #[cfg(any(test, feature = "testing"))]
    pub fn ended(phase: Phase) -> Self {
        Self {
            phase,
            ..Self::default()
        }
    }

    /// The same status with these dots, for the editor's tests.
    #[cfg(any(test, feature = "testing"))]
    #[must_use]
    pub fn with_breakpoints(mut self, lines: &[usize]) -> Self {
        self.breakpoints = Arc::new(lines.iter().copied().collect());
        self
    }

    /// A run about to start, with `total` steps queued from `source`.
    #[must_use]
    pub fn queued(total: usize, source: Arc<str>) -> Self {
        Self {
            total,
            source,
            phase: Phase::Running,
            ..Self::default()
        }
    }

    /// The run this status belongs to: the same `Arc` for every copy of one
    /// run's status, a new one for each run.
    pub const fn run(&self) -> &Arc<()> {
        &self.identity
    }

    /// The immutable source snapshot used by this run.
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }

    /// The executor's current phase or the last run's final outcome.
    #[must_use]
    pub const fn phase(&self) -> Phase {
        self.phase
    }

    /// The active or last executed statement's one-based source line.
    #[must_use]
    pub const fn line(&self) -> Option<usize> {
        self.line
    }

    /// Actions that finished, and the number of accepted action lines.
    ///
    /// A structured run can skip or repeat a line. Use the phase to detect completion.
    #[must_use]
    pub const fn progress(&self) -> (usize, usize) {
        (self.completed_steps, self.total)
    }

    /// The lines this run pauses before.
    #[must_use]
    pub fn breakpoints(&self) -> &std::collections::BTreeSet<usize> {
        &self.breakpoints
    }

    /// The interpreter's state, for a program with control flow.
    #[must_use]
    pub const fn flow(&self) -> Option<&FlowStatus> {
        self.flow.as_ref()
    }

    /// Time spent in the run, excluding explicit pauses between actions.
    #[must_use]
    pub const fn elapsed(&self) -> Duration {
        self.elapsed
    }

    /// The run length the player chose for this run.
    #[must_use]
    pub const fn length(&self) -> super::RunLength {
        self.length
    }

    /// Recent execution events, oldest first.
    #[must_use]
    pub fn events(&self) -> &VecDeque<RunEvent> {
        &self.events
    }

    /// Records an event at the current line, dropping the oldest once the
    /// history is full.
    pub fn event(&mut self, message: impl Into<String>) {
        if self.events.len() == HISTORY_LIMIT {
            self.events.pop_front();
        }
        self.events.push_back(RunEvent {
            line: self.line,
            message: message.into(),
        });
        self.revision = self.revision.wrapping_add(1);
    }

    /// Starts the next step, at `line` of the source.
    pub fn begin(&mut self, line: Option<usize>) {
        self.line = line;
        self.started_steps += 1;
        self.step_pending = true;
        self.phase = Phase::Running;
        self.event(format!("Started step {}", self.started_steps));
    }

    /// Finishes the step in progress, if one is.
    pub fn complete_step(&mut self) {
        if std::mem::take(&mut self.step_pending) {
            self.completed_steps += 1;
            self.event(format!("Finished step {}", self.completed_steps));
        }
    }

    /// Names the line an outcome belongs to when it is an earlier step's,
    /// as a refusal that comes after the run moved on.
    pub fn at_line(&mut self, line: Option<usize>) {
        self.line = line;
    }

    /// Ends the run in `phase`, with a last event saying why.
    pub fn finish(&mut self, phase: Phase, message: impl Into<String>) {
        self.phase = phase;
        self.event(message);
    }
}

/// A control request consumed by the driver before it injects more input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// Pause after the action in progress.
    Pause,
    /// Go on from a pause.
    Resume,
    /// Run one statement; a call runs to its return.
    Step,
    /// Run one statement; a call stops at the function's first statement.
    StepInto,
    /// Run until the call returns, or the innermost block around the paused
    /// statement is left.
    StepOut,
    /// Resume until this statement line, once.
    RunTo(usize),
    /// End the run.
    Stop,
}

/// Pauses occur only at action boundaries, after held input has been released.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RunMode {
    /// Running from action to action.
    #[default]
    Continuous,
    /// A pause was asked for and waits for the action in progress to end.
    PauseRequested,
    /// Paused since this moment of the run's clock.
    Paused(Duration),
    /// Running one statement, then pausing again.
    OneStep,
}

/// The UI's pending request. A stop takes precedence over another pending
/// request. Breakpoint dots changed while paused wait beside it.
#[derive(Default, Resource)]
pub struct RunControl {
    request: Option<Request>,
    owner: Option<Arc<()>>,
    breakpoints: Option<std::collections::BTreeSet<usize>>,
}

impl RunControl {
    /// Asks the run for this; a pending stop is kept over anything else.
    pub fn request(&mut self, request: Request) {
        if self.request != Some(Request::Stop) || request == Request::Stop {
            self.request = Some(request);
            self.owner = None;
        }
    }

    /// A hotbutton controls only the execution it observed when pressed.
    pub fn request_for(&mut self, owner: &Arc<()>, request: Request) {
        let stopping_this_run = self.request == Some(Request::Stop)
            && self
                .owner
                .as_ref()
                .is_none_or(|asked| Arc::ptr_eq(asked, owner));
        if !stopping_this_run {
            self.request = Some(request);
            self.owner = Some(owner.clone());
        }
    }

    /// Takes the pending request for the run `owner` names; one asked of
    /// another run is dropped.
    pub fn take_for(&mut self, owner: &Arc<()>) -> Option<Request> {
        let matches = self
            .owner
            .take()
            .is_none_or(|asked| Arc::ptr_eq(&asked, owner));
        self.take().filter(|_| matches)
    }

    /// Takes the pending request, whichever run it was asked of.
    pub fn take(&mut self) -> Option<Request> {
        self.owner = None;
        self.request.take()
    }

    /// The statement lines the run pauses at from now on.
    pub fn set_breakpoints(&mut self, lines: std::collections::BTreeSet<usize>) {
        self.breakpoints = Some(lines);
    }

    /// Takes the changed breakpoint lines, if the dots changed.
    pub fn take_breakpoints(&mut self) -> Option<std::collections::BTreeSet<usize>> {
        self.breakpoints.take()
    }

    /// The request waiting for the run, for the editor's tests.
    #[cfg(any(test, feature = "testing"))]
    pub const fn pending(&self) -> Option<Request> {
        self.request
    }

    /// The dots waiting for the run, for the editor's tests.
    #[cfg(any(test, feature = "testing"))]
    pub const fn pending_breakpoints(&self) -> Option<&std::collections::BTreeSet<usize>> {
        self.breakpoints.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stopping_wins_over_a_later_resume() {
        let mut control = RunControl::default();
        control.request(Request::Stop);
        control.request(Request::Resume);
        assert_eq!(control.take(), Some(Request::Stop));
        assert_eq!(control.take(), None);
        let previous = Arc::new(());
        let current = Arc::new(());
        control.request_for(&previous, Request::Stop);
        control.request_for(&current, Request::Resume);
        assert_eq!(control.take_for(&current), Some(Request::Resume));
        control.request_for(&previous, Request::Stop);
        control.request(Request::Stop);
        assert_eq!(control.take_for(&current), Some(Request::Stop));
    }

    #[test]
    fn completing_an_action_twice_does_not_advance_progress_twice() {
        let mut status = RunStatus::queued(2, Arc::from("# note\nreport(\"sample\")\n"));
        status.begin(Some(2));
        status.complete_step();
        status.complete_step();
        assert_eq!(status.progress(), (1, 2));
        assert_eq!(status.line(), Some(2));
        status.finish(Phase::Failed, "Expected result did not arrive");
        assert!(!status.phase().active());
        assert_eq!(status.events().back().unwrap().line, Some(2));
    }

    #[test]
    fn execution_history_is_bounded() {
        let mut status = RunStatus::default();
        for index in 0..200 {
            status.event(format!("step {index}"));
        }
        assert_eq!(status.events().len(), HISTORY_LIMIT);
        assert_eq!(status.events().back().unwrap().message, "step 199");
    }
}
