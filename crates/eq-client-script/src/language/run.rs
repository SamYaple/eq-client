//! A cooperative interpreter. An action is handed off to the ordinary script driver.

use std::time::Duration;

use super::{
    Code, Value,
    compile::{Argument, MAX_ITERATIONS, Op, Variable},
    observe::Observe,
};
use crate::{Instruction, QueuedStep, RunStatus, parse::MAX_STEPS};

const MAX_EXECUTED: usize = 5_000;
/// Nested calls, recursion included.
const MAX_DEPTH: usize = 8;
/// Pace repeated actions independently of frame rate. Linear scripts keep their normal cadence.
const ACTION_INTERVAL: Duration = Duration::from_millis(100);

/// What one turn of a run came to.
pub enum Tick {
    /// An action for the host to carry out.
    Action(QueuedStep),
    /// Only logic ran; the host has nothing to do this turn.
    Logic,
}

/// A program in progress: its variables, loops and calls, and the action
/// it hands the host next.
pub struct Run {
    code: Code,
    actions: Vec<Instruction>,
    /// Each slot's value; `None` until its declaration or assignment runs.
    values: Vec<Option<Value>>,
    /// Each slot's line for the state panel, empty until set.
    summaries: Vec<String>,
    /// The loops open in the running function, or at the top level.
    loops: Vec<Iteration>,
    /// One entry per call in progress, innermost last.
    frames: Vec<Frame>,
    pc: usize,
    next_action: Duration,
    yielded_actions: usize,
    /// Whether the run keeps the default length's counts of statements,
    /// actions and loop iterations; the player's longer length lifts them.
    counted: bool,
    /// The `else` line just entered by a false condition, until the driver
    /// checks it for a breakpoint.
    edge: Option<usize>,
}

/// A call in progress: where it returns to, and what it set aside.
struct Frame {
    function: usize,
    return_pc: usize,
    /// The call's line.
    line: usize,
    /// The function's slots as the caller had them, restored on return,
    /// so a recursive call has its own.
    saved: Vec<(Option<Value>, String)>,
    /// The caller's open loops.
    loops: Vec<Iteration>,
}

struct Iteration {
    header: usize,
    number: u64,
    /// None for a `while` with no written cap.
    limit: Option<u64>,
}

impl Run {
    /// A run of `code` from its first statement, over the program's actions.
    #[must_use]
    pub fn new(code: Code, actions: Vec<Instruction>) -> Self {
        let values = vec![None; code.variables.len()];
        let summaries = vec![String::new(); code.variables.len()];
        let mut run = Self {
            code,
            actions,
            values,
            summaries,
            loops: Vec::new(),
            frames: Vec::new(),
            pc: 0,
            next_action: Duration::ZERO,
            yielded_actions: 0,
            counted: true,
            edge: None,
        };
        run.skip_jumps();
        run
    }

    /// The line of the statement that runs next, if any. A function's
    /// implicit return at the end of its body is no statement.
    pub fn next_line(&self) -> Option<usize> {
        if self.done() {
            return None;
        }
        self.code
            .ops
            .get(self.pc)
            .filter(|located| !matches!(located.op, Op::Return { explicit: false }))
            .map(|located| located.line)
    }

    /// Calls in progress.
    pub fn depth(&self) -> usize {
        self.frames.len()
    }

    /// Whether the next op calls a function.
    pub fn calls_next(&self) -> bool {
        self.code
            .ops
            .get(self.pc)
            .is_some_and(|located| matches!(located.op, Op::Call { .. }))
    }

    /// The `else` entered since the last check, once.
    pub const fn take_edge(&mut self) -> Option<usize> {
        self.edge.take()
    }

    /// The op that runs next; the end of the program when done.
    pub const fn position(&self) -> usize {
        self.pc
    }

    /// The ops of the innermost block around the next statement, its header
    /// included.
    pub fn innermost_block(&self) -> Option<std::ops::Range<usize>> {
        self.code
            .blocks
            .iter()
            .filter(|range| range.contains(&self.pc))
            .min_by_key(|range| range.len())
            .cloned()
    }

    /// Internal jumps carry no statement; the runner never rests on one.
    fn skip_jumps(&mut self) {
        while let Some(Op::Jump(destination)) =
            self.code.ops.get(self.pc).map(|located| &located.op)
        {
            self.pc = *destination;
        }
    }

    /// The top level has ended. Function bodies after it run only inside
    /// a call.
    pub fn done(&self) -> bool {
        self.frames.is_empty() && self.pc >= self.code.end
    }

    /// Whether the next action must still wait, so repeated actions keep
    /// one pace at any frame rate.
    #[must_use]
    pub fn paced(&self, now: Duration) -> bool {
        now < self.next_action
            && self
                .code
                .ops
                .get(self.pc)
                .is_some_and(|located| matches!(located.op, Op::Action(_) | Op::Compose { .. }))
    }

    /// Keeps or lifts the default length's counts, as the player's run
    /// length says.
    pub const fn counted(&mut self, counted: bool) {
        self.counted = counted;
    }

    /// Runs logic until the next action, the turn's budget or the end,
    /// reading client fields through `sight`.
    ///
    /// # Errors
    /// The run error to stop with, such as a limit passed or a value of the
    /// wrong kind, naming the function and call it happened in.
    pub fn tick(
        &mut self,
        sight: &impl Observe,
        progress: &mut RunStatus,
        now: Duration,
    ) -> Result<Tick, String> {
        self.execute(sight, progress, now)
    }

    /// A run error inside a function names the function and its call.
    fn located(&self, message: String) -> String {
        match self.frames.last() {
            Some(frame) => format!(
                "{message} (in {}, called from line {})",
                self.code.functions[frame.function].name, frame.line
            ),
            None => message,
        }
    }

    /// Evaluate in the running frame, naming a variable read before it is set.
    fn evaluate(
        &self,
        expression: &super::expression::Expr,
        read: &impl Observe,
    ) -> Result<Value, String> {
        expression.evaluate(&self.values, read).map_err(|message| {
            if message != super::expression::UNSET {
                return message.to_owned();
            }
            let mut reads = Vec::new();
            expression.reads(&mut reads);
            reads
                .into_iter()
                .find(|index| self.values[*index].is_none())
                .map_or_else(
                    || message.to_owned(),
                    |index| {
                        format!(
                            "'{}' is read before its declaration ran",
                            self.code.variables[index].name
                        )
                    },
                )
        })
    }

    fn execute(
        &mut self,
        read: &impl Observe,
        progress: &mut RunStatus,
        now: Duration,
    ) -> Result<Tick, String> {
        let result = self.step(read, progress, now);
        let flow = progress
            .flow
            .as_mut()
            .expect("structured run has flow status");
        self.show(flow);
        result.map_err(|message| self.located(message))
    }

    #[allow(clippy::too_many_lines, reason = "one arm per op")]
    fn step(
        &mut self,
        read: &impl Observe,
        progress: &mut RunStatus,
        now: Duration,
    ) -> Result<Tick, String> {
        if self.done() {
            return Ok(Tick::Logic);
        }
        let Some(located) = self.code.ops.get(self.pc) else {
            return Ok(Tick::Logic);
        };
        progress.line = Some(located.line);
        let flow = progress
            .flow
            .as_mut()
            .expect("structured run has flow status");
        // A return is the end of a call, not a statement of its own.
        if !matches!(located.op, Op::Return { .. }) {
            if self.counted && flow.statements >= MAX_EXECUTED {
                return Err(format!(
                    "maximum of {MAX_EXECUTED} executed statements reached"
                ));
            }
            flow.statements = flow.statements.saturating_add(1);
        }

        let header = self.pc;
        self.pc += 1;
        let tick = match &located.op {
            Op::Action(index) => {
                if self.counted && self.yielded_actions >= MAX_STEPS {
                    return Err(format!("maximum of {MAX_STEPS} executed actions reached"));
                }
                self.yielded_actions = self.yielded_actions.saturating_add(1);
                let action = &self.actions[*index];
                self.next_action = now + ACTION_INTERVAL;
                Tick::Action(QueuedStep {
                    step: action.step.clone(),
                    line: Some(action.line),
                })
            }
            Op::Compose { command, arguments } => {
                if self.counted && self.yielded_actions >= MAX_STEPS {
                    return Err(format!("maximum of {MAX_STEPS} executed actions reached"));
                }
                let mut words = Vec::with_capacity(arguments.len());
                for argument in arguments {
                    words.push(match argument {
                        Argument::Word(word) => word.clone(),
                        Argument::Number(expression) => match self.evaluate(expression, read)? {
                            Value::Int(number) => number.to_string(),
                            Value::Unknown => {
                                return Err(format!("an argument of {command} is unknown"));
                            }
                            Value::Stale => {
                                return Err(format!("an argument of {command} is stale"));
                            }
                            _ => unreachable!("action expressions were checked to be int"),
                        },
                    });
                }
                let words = words.iter().map(String::as_str).collect::<Vec<_>>();
                let step = crate::parse::parse_words(command, &words)
                    .map_err(|message| format!("{command}({}): {message}", words.join(", ")))?;
                self.yielded_actions = self.yielded_actions.saturating_add(1);
                self.next_action = now + ACTION_INTERVAL;
                Tick::Action(QueuedStep {
                    step,
                    line: Some(located.line),
                })
            }
            Op::Store(index, expression) | Op::Assign(index, expression) => {
                let name = self.code.variables[*index].name.clone();
                // A function can assign a global only once its declaration
                // has run, as it can read one.
                if matches!(located.op, Op::Assign(..)) && self.values[*index].is_none() {
                    return Err(format!("'{name}' is assigned before its declaration ran"));
                }
                let value = self.evaluate(expression, read)?;
                self.store(*index, value);
                progress.event(format!("Set {name}"));
                Tick::Logic
            }
            Op::If {
                condition,
                otherwise,
            } => {
                let take = boolean(&self.evaluate(condition, read)?)?;
                flow.branch = Some((located.line, take));
                if !take {
                    self.pc = *otherwise;
                    self.edge = self
                        .code
                        .else_edges
                        .iter()
                        .find(|(entry, _)| *entry == header)
                        .map(|(_, line)| *line);
                }
                progress.event(format!("If condition is {take}"));
                Tick::Logic
            }
            Op::Repeat {
                count,
                exit,
                variable,
            } => {
                let (exit, variable) = (*exit, *variable);
                let limit = if let Some(iteration) =
                    self.loops.last().filter(|entry| entry.header == header)
                {
                    iteration.limit
                } else {
                    Some(repeat_count(&self.evaluate(count, read)?, self.counted)?)
                };
                self.iteration(progress, header, exit, limit, true);
                if let Some(variable) = variable
                    && let Some(entry) = self.loops.last().filter(|entry| entry.header == header)
                {
                    let value = Value::Int(i64::try_from(entry.number - 1).unwrap_or(i64::MAX));
                    self.store(variable, value);
                }
                Tick::Logic
            }
            Op::Break(loop_header) => {
                if self
                    .loops
                    .last()
                    .is_some_and(|entry| entry.header == *loop_header)
                {
                    self.loops.pop();
                }
                self.pc = match &self.code.ops[*loop_header].op {
                    Op::Repeat { exit, .. } | Op::While { exit, .. } => *exit,
                    _ => unreachable!("break targets a loop header"),
                };
                self.show_loops(progress);
                progress.event("Break");
                Tick::Logic
            }
            Op::Continue(loop_header) => {
                self.pc = *loop_header;
                progress.event("Continue");
                Tick::Logic
            }
            Op::While {
                condition,
                limit,
                exit,
            } => {
                let exhausted = self.loops.last().is_some_and(|entry| {
                    entry.header == header && Some(entry.number) == entry.limit
                });
                let take = exhausted || boolean(&self.evaluate(condition, read)?)?;
                self.iteration(progress, header, *exit, limit.map(u64::from), take);
                Tick::Logic
            }
            Op::Call {
                function,
                arguments,
            } => {
                let (function, call_line) = (*function, located.line);
                let name = self.code.functions[function].name.clone();
                if self.frames.len() == MAX_DEPTH {
                    return Err(format!(
                        "calls can nest at most {MAX_DEPTH} deep; this call to {name} would be the {}th",
                        MAX_DEPTH + 1
                    ));
                }
                // Arguments are read in the caller, before the callee's
                // slots are set aside.
                let values = arguments
                    .iter()
                    .map(|argument| self.evaluate(argument, read))
                    .collect::<Result<Vec<_>, _>>()?;
                let target = &self.code.functions[function];
                let saved = target
                    .locals
                    .iter()
                    .map(|slot| {
                        (
                            self.values[*slot].take(),
                            std::mem::take(&mut self.summaries[*slot]),
                        )
                    })
                    .collect();
                let (entry, line) = (target.entry, target.line);
                for (slot, value) in target.parameters.clone().into_iter().zip(values) {
                    self.store(slot, value);
                }
                self.frames.push(Frame {
                    function,
                    return_pc: self.pc,
                    line: call_line,
                    saved,
                    loops: std::mem::take(&mut self.loops),
                });
                self.pc = entry;
                // A dot on the `def` line pauses as the call enters.
                self.edge = Some(line);
                self.show_loops(progress);
                progress.event(format!("Call {name}"));
                Tick::Logic
            }
            Op::Return { .. } => {
                let frame = self.frames.pop().expect("a return runs inside a call");
                let target = &self.code.functions[frame.function];
                for (slot, (value, summary)) in target.locals.iter().zip(frame.saved) {
                    self.values[*slot] = value;
                    self.summaries[*slot] = summary;
                }
                // Loops open in the call end with it.
                self.loops = frame.loops;
                self.pc = frame.return_pc;
                let name = target.name.clone();
                self.show_loops(progress);
                progress.event(format!("Return from {name}"));
                Tick::Logic
            }
            Op::Jump(_) => unreachable!("internal jumps are normalized at the statement boundary"),
        };
        // Forward skips and the loop backedge do not use a step or run any code.
        // Every backedge lands on a visible loop header, so chains are bounded.
        self.skip_jumps();
        Ok(tick)
    }

    fn iteration(
        &mut self,
        progress: &mut RunStatus,
        header: usize,
        exit: usize,
        limit: Option<u64>,
        take: bool,
    ) {
        let mut entering = self.loops.last_mut().filter(|entry| entry.header == header);
        let finished = entering
            .as_ref()
            .is_some_and(|entry| Some(entry.number) == entry.limit);
        let event = if !take || limit == Some(0) || finished {
            if entering.is_some() {
                self.loops.pop();
            }
            self.pc = exit;
            match (take, limit, &self.code.ops[header].op) {
                (false, _, _) => "While condition is false".into(),
                (_, Some(0), _) => "Range count is zero".into(),
                (_, _, Op::While { .. }) => "While iteration limit reached".into(),
                _ => "For loop finished".into(),
            }
        } else {
            let number = if let Some(entry) = entering.take() {
                entry.number += 1;
                entry.number
            } else {
                self.loops.push(Iteration {
                    header,
                    number: 1,
                    limit,
                });
                1
            };
            match limit {
                Some(limit) => format!("Iteration {number}/{limit}"),
                None => format!("Iteration {number}"),
            }
        };
        self.show_loops(progress);
        progress.event(event);
    }

    fn show_loops(&self, progress: &mut RunStatus) {
        progress
            .flow
            .as_mut()
            .expect("structured run has flow status")
            .loops = self
            .loops
            .iter()
            .map(|entry| (self.code.ops[entry.header].line, entry.number, entry.limit))
            .collect();
    }

    /// Set a variable and its line in the state panel. Summaries are kept by
    /// slot; one not yet set, such as a loop's that never ran, is empty.
    fn store(&mut self, index: usize, value: Value) {
        let variable: &Variable = &self.code.variables[index];
        self.summaries[index] = format!("{}: {} = {value}", variable.name, variable.kind);
        self.values[index] = Some(value);
    }

    /// The state panel's variables, the running call's first and then the
    /// globals, and the calls in progress, each with its current line.
    fn show(&self, flow: &mut crate::execution::FlowStatus) {
        let current = self.frames.last().map(|frame| frame.function);
        let summary = |index: usize| self.summaries[index].clone();
        let mut shown = Vec::new();
        if let Some(function) = current {
            shown.extend(
                self.code.functions[function]
                    .locals
                    .iter()
                    .map(|slot| summary(*slot)),
            );
        }
        shown.extend(
            self.code
                .variables
                .iter()
                .enumerate()
                .filter(|(_, variable)| variable.function.is_none())
                .map(|(index, _)| summary(index)),
        );
        shown.retain(|line| !line.is_empty());
        flow.variables = shown;
        let here = self
            .next_line()
            .or_else(|| self.code.ops.get(self.pc).map(|located| located.line));
        flow.calls = self
            .frames
            .iter()
            .enumerate()
            .map(|(index, frame)| {
                let line = self
                    .frames
                    .get(index + 1)
                    .map(|inner| inner.line)
                    .or(here)
                    .unwrap_or(frame.line);
                (self.code.functions[frame.function].name.clone(), line)
            })
            .collect();
    }
}

fn boolean(value: &Value) -> Result<bool, String> {
    match value {
        Value::Bool(value) => Ok(*value),
        Value::Unknown | Value::Stale => Err(format!(
            "condition is {value}; guard unavailable values with known() or stale()"
        )),
        _ => unreachable!("condition type was checked during compilation"),
    }
}

/// A `for` loop's count: up to 100 under the default length, any count that
/// isn't negative under the player's longer one.
fn repeat_count(value: &Value, counted: bool) -> Result<u64, String> {
    match value {
        Value::Int(value) if !counted || *value <= MAX_ITERATIONS => {
            u64::try_from(*value).map_err(|_| "range count can't be negative".into())
        }
        Value::Int(_) => Err(format!(
            "range count must be from 0 to {MAX_ITERATIONS} under the default run length"
        )),
        Value::Unknown | Value::Stale => Err(format!("range count is {value}")),
        _ => unreachable!("range count type was checked during compilation"),
    }
}

#[cfg(test)]
mod tests;
