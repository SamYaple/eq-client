//! Bounded scenarios shared by the in-game workbench and command-line runner.
//!
//! Public-server runs require focus unless background input is explicitly enabled.
//! Offline and network-constrained local test runs can proceed without focus;
//! all runs have bounded time and use the ordinary input and action paths.
//! Attended clicks wait for the real pointer to leave the window. Explicit
//! background ownership isolates native UI focus without moving that pointer;
//! each click
//! and hover first glides the script's own pointer to its control (the
//! `pointer` module), scrolling a list the control has scrolled out of view as
//! the wheel does, and lands only on the control under it. A followed
//! script keeps reading complete lines appended to its file, under the same limits.
//! `gm` lines, `chat`, emote, roll and `social` steps run on any server, as
//! the player's own would; the server decides what a `#` line does (6.584).
//! Only the `gm("depop")` helper for a selected NPC is local-test only.
pub(crate) mod control;
mod input;
pub(crate) use eq_client_script::language;
pub use eq_client_script::parse;
pub use eq_client_script::{MAX_MINUTES, RunLength};
use eq_client_script::{execution, program, source};
pub(crate) use input::AuthoredInput;
pub use input::InputMode;
pub(crate) use input::world::WorldInput;
pub(super) use input::world::apply as world_input;
pub(super) use input::{install as install_input, interrupt_walk};
mod chase_route;
pub(super) use crate::motion::drops;
pub(crate) mod pointer;
mod report;
mod safeguards;
mod scope;
mod screenshot;
mod sight;
mod walking;
pub(crate) use scope::{ExpectedWorld, refusal as world_refusal};

use eq_client_core::alternate_advancement::AdvancementCommand;
use eq_client_core::{stamp::Stamp, targets::TargetCommand};
use execution::RunMode;
pub use execution::{Phase, RunEvent, RunStatus};
pub(crate) use execution::{Request, RunControl};
use program::{AppendError, QueuedStep};
pub use program::{Instruction, MAX_SOURCE_BYTES, ParseError, Program};
pub use source::read_source;

pub use parse::{
    AbilityPage, BookEdit, CharacterClick, ClickTarget, MapButton, MapControl, PickButton,
    PlaceDestination, RaidClick, ReportWindow, SliderClick, Step, TradeClick, TrainingClick,
    WINDOW_KEYS, names_window,
};
pub(crate) use pointer::ScriptPointer;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bevy::prelude::*;
use bevy::render::view::screenshot::Screenshot;
use bevy::window::PrimaryWindow;

use crate::keys::Act;
use parse::{MAX_STEPS, MAX_WAIT, MoveCommand};

/// The command the steps that move toward something hold: forward the way
/// the character faces, as normal Forward-plus-Turn guidance does.
#[cfg(test)]
const FORWARD: Act = Act::Forward;

const HEADROOM_REFUSED: &str =
    "walk refused: too little headroom over the floor ahead to stand there";
/// Longest a `face` step waits for admitted movement to have its heading: a half
/// turn at the turn keys' rate takes about a second.
const FACE_LIMIT: Duration = Duration::from_secs(5);
/// How near the admitted heading must come to a `face` step's, in
/// heading units.
const FACED: f32 = 0.5;
const MAX_ONLINE_WAIT: Duration = Duration::from_mins(3);
const FOLLOW_POLL: Duration = Duration::from_millis(250);
/// Path positions searched per frame, keeping each frame short.
const SEARCH_BUDGET: usize = 1500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DropResponse {
    FindRoute,
    Stop(&'static str),
}
/// A frame at least this long is logged while a script runs: past it, a
/// frame shows as a hitch.
const SLOW_FRAME: Duration = Duration::from_millis(50);
/// A walk's call into its route at least this long is logged, with what the
/// route was doing.
const SLOW_ROUTE_CALL: Duration = Duration::from_millis(5);

/// Remaining steps and the one in progress.
#[derive(Resource)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "pause, local/offline policies and current input ownership are independent facts"
)]
pub struct Script {
    steps: VecDeque<QueuedStep>,
    language: Option<language::Run>,
    current: Option<(Step, Duration)>,
    progress: RunStatus,
    mode: RunMode,
    /// This frame successfully queued a social using the single-step control.
    stepped_social: bool,
    /// When this run last sent chat (a chat or social step), and that
    /// step's line: a chat pace refusal after it fails the run there (6.523).
    chatted: Option<(std::time::Instant, Option<usize>)>,
    held: Vec<KeyCode>,
    /// Explicit holds which survive ordinary step completion.
    latched: Vec<KeyCode>,
    /// The movement commands a moving step holds itself, as the key map
    /// resolves a held key to them, so the step moves under any key table.
    acts: Vec<Act>,
    /// The heading a `face` step turns the player to, until it is reached.
    facing: Option<f32>,
    /// A route's desired bearing, consumed by the normal turn owner.
    guidance: Option<f32>,
    /// The mouse button a scripted click holds down until the next frame.
    clicked: Option<MouseButton>,
    /// A bounded semantic gesture captured over visible world space.
    world_gesture: Option<input::world::WorldGesture>,
    /// The control a scripted click pressed, which the pointer is over as
    /// the button is let go.
    pressed: Option<Entity>,
    /// A click on a thing in the scene under way (checklist 6.587).
    scene: Option<SceneClick>,
    started: Option<Duration>,
    /// Whether this run has entered a live session that must remain connected.
    session: RunSession,
    crossing: Option<safeguards::Crossing>,
    guards: safeguards::Guards,
    paused: bool,
    /// Newest chat line already included in a report.
    chat_seen: u64,
    /// Newest chat line `seen_text` and `wait_text` look past: set when the
    /// run first drives, and moved up only by `forget_text`.
    text_mark: Option<u64>,
    /// Most recent same-zone movement receipt before the run or already consumed.
    relocation_seen: Option<(u64, u64)>,
    /// Script file still being appended to, with the bytes already read.
    follow: Option<Follow>,
    accepted: usize,
    /// The session only reaches servers on this machine's network (a local
    /// `EQEmu` test server): `gm` steps may send `#` commands there, and steps run
    /// without anyone watching the window.
    local: bool,
    /// The preview runs offline: no step can reach a server, so steps run
    /// without anyone watching the window, but `gm` steps stay refused.
    offline: bool,
    input_mode: InputMode,
    /// How long the player lets this run go.
    length: RunLength,
    /// True only after this frame's background ownership check succeeds.
    owns_input: bool,
    /// Explicit consent for known damaging descents, for this run only.
    allow_drops: bool,
    /// A live chase retains the actor selected at its start, across replans.
    chase_actor: Option<(u64, u64)>,
    chase_needs_route: bool,
    chase_edges: chase_route::Edges,
    chase_route_reason: Option<&'static str>,
    drop_refusal_seen: Option<std::time::Instant>,
    /// The route a `walk` step is searching for or following.
    route: Option<eq_client_core::movement::Route>,
    walk_scope: Option<walking::Scope>,
    walk_generation: Option<walking::Generation>,
    walk_waiting: Option<&'static str>,
    /// Detached camera time does not spend a destination's steering timeout.
    walk_camera_pause: Option<Duration>,
    place: Option<walking::PlaceGoal>,
    place_lookup: Option<walking::FindingExit>,
    /// The closed door the walk is opening, if any.
    door_wait: Option<DoorWait>,
    /// Where the walk last headed, for the stall line and the follower trace.
    following: Option<Following>,
    /// Since when a following walk has seen no movement sample sent, and
    /// whether it has said so.
    quiet: Option<Quiet>,
    /// While a walk's route searches: when the search began, the last frame,
    /// and the longest frame so far, so the log shows how long the walk
    /// waited and whether the search held frames up.
    search_frames: Option<SearchFrames>,
    /// When the last frame ran, so a slow one is logged with what the script
    /// was doing.
    last_frame: Option<Duration>,
    /// The control a `hover` step rests the pointer on, until the next click
    /// or hover.
    hovering: Option<Entity>,
    /// The script pointer's glide to the control a click or hover names.
    glide: Option<pointer::Glide>,
    /// The wheel turning over a list until the control a click or hover
    /// names shows whole in it, before the glide to the control.
    scrolling: Option<pointer::Scrolling>,
    /// The notch the wheel turns this frame over a list, in pixels with
    /// upward positive, which [`pointer::turn`] gives the list.
    notch: Option<(Entity, f32)>,
    /// The control the script pointer last hovered on its way, whose hover
    /// it clears as it leaves.
    pointed: Option<Entity>,
    /// The spawn a `wait_dead` or `chase` step waits on: the target as it
    /// started.
    awaited: Option<u16>,
    /// The world container an `approach object` or `walk object` step walks
    /// toward, chosen as it started.
    approached: Option<u32>,
    /// A `chase` step's view of its target: the last report it saw and when,
    /// so the aim carries that report forward as the target is drawn.
    chase_seen: Option<(eq_client_core::WorldPosition, Duration)>,
    /// The count of the world's creation answers when a `create` step sent
    /// its request, so the step waits for the next.
    created_before: Option<u64>,
    /// Full intent captured by the ordinary character-deletion owner.
    deleting: Option<eq_client_core::deletion::Request>,
    /// The queued menu entry's opener, first waiting for its guarded click
    /// to finish, then for the menu's state after the local release. A
    /// release does not establish that the menu's handler opened it.
    menu_opening: Option<MenuOpening>,
    /// Breakpoint state beyond the lines themselves, which the run status holds.
    debug: Debugging,
}

/// What the run pauses for besides an ordinary Pause.
#[derive(Default)]
struct Debugging {
    /// The line a breakpoint just paused before: the next check lets it run.
    skip: Option<usize>,
    /// A one-time stop, from Run to cursor.
    run_to: Option<usize>,
    /// Step out: where the run pauses next.
    out: Option<Out>,
    /// Step over a call: pause at the next statement at its depth or
    /// shallower, once it has started.
    over: Option<Over>,
}

/// A Step over under way.
#[derive(Clone, Copy)]
struct Over {
    /// The call depth the call was made at.
    depth: usize,
    /// Whether the call has started, so a return to `depth` ends it.
    entered: bool,
}

/// Where Step out pauses.
enum Out {
    /// The first statement outside these ops, at this call depth.
    Block(std::ops::Range<usize>, usize),
    /// The first statement after the call at this depth returns.
    Call(usize),
}

/// Login and offline scripts need no admission; admitted runs end with the session.
#[derive(Clone, Copy, PartialEq, Eq)]
enum RunSession {
    BeforeAdmission,
    Admitted,
}

/// A walk's frames while its route searches.
#[derive(Clone, Copy)]
struct SearchFrames {
    began: Duration,
    last: Duration,
    slowest: Duration,
    /// Frames so far, counting the one that began the search as 1.
    count: u32,
}

struct Follow {
    path: PathBuf,
    offset: usize,
    next_poll: Duration,
    idle: bool,
}

impl Script {
    /// Queues validated steps.
    #[must_use]
    pub fn new(steps: Vec<Step>) -> Self {
        Self {
            accepted: steps.len(),
            progress: RunStatus::queued(steps.len(), std::sync::Arc::from("")),
            mode: RunMode::Continuous,
            stepped_social: false,
            chatted: None,
            steps: steps
                .into_iter()
                .map(|step| QueuedStep { step, line: None })
                .collect(),
            language: None,
            current: None,
            held: Vec::new(),
            latched: Vec::new(),
            acts: Vec::new(),
            facing: None,
            guidance: None,
            clicked: None,
            world_gesture: None,
            pressed: None,
            scene: None,
            started: None,
            session: RunSession::BeforeAdmission,
            crossing: None,
            guards: safeguards::Guards::default(),
            paused: false,
            chat_seen: 0,
            text_mark: None,
            relocation_seen: None,
            follow: None,
            local: false,
            offline: false,
            input_mode: InputMode::Attended,
            length: RunLength::Default,
            owns_input: false,
            allow_drops: false,
            chase_actor: None,
            chase_needs_route: false,
            chase_edges: chase_route::Edges::Grounded,
            chase_route_reason: None,
            drop_refusal_seen: None,
            route: None,
            walk_scope: None,
            walk_generation: None,
            walk_waiting: None,
            walk_camera_pause: None,
            place: None,
            place_lookup: None,
            door_wait: None,
            following: None,
            quiet: None,
            search_frames: None,
            last_frame: None,
            hovering: None,
            glide: None,
            scrolling: None,
            notch: None,
            pointed: None,
            awaited: None,
            approached: None,
            chase_seen: None,
            created_before: None,
            deleting: None,
            menu_opening: None,
            debug: Debugging::default(),
        }
    }

    /// Pauses before each of these source lines runs, every time, and once at
    /// `run_to`. Lines without a statement are never reached.
    #[must_use]
    pub fn with_breakpoints(
        mut self,
        lines: std::collections::BTreeSet<usize>,
        run_to: Option<usize>,
    ) -> Self {
        self.progress.breakpoints = std::sync::Arc::new(lines);
        self.debug.run_to = run_to;
        self
    }

    /// Queues a source snapshot, retaining line numbers for progress and errors.
    #[must_use]
    pub fn from_program(program: Program) -> Self {
        let accepted = program.statement_count();
        // Actions with expression arguments count as action lines too.
        let actions = program.action_count();
        let (source, instructions, code) = program.into_parts();
        let mut script = Self {
            accepted,
            progress: RunStatus::queued(actions, source),
            ..Self::new(Vec::new())
        };
        if let Some(code) = code {
            script.language = Some(language::Run::new(code, instructions));
            script.progress.flow = Some(execution::FlowStatus::default());
        } else {
            script.steps = instructions
                .into_iter()
                .map(|instruction| QueuedStep {
                    step: instruction.step,
                    line: Some(instruction.line),
                })
                .collect();
        }
        script
    }

    /// Builds a viewer run with the process's explicit input policy and the
    /// existing local/offline permissions. Replacement runs use this same path.
    #[must_use]
    pub fn for_viewer(program: Program, config: &crate::ViewerConfig, online: bool) -> Self {
        Self::from_program(program)
            .local_session(config.local_session)
            .offline_preview(!online)
            .input_mode(config.script_input_mode)
            .run_length(config.script_run_length)
    }

    /// The current run's typed progress, including its immutable source snapshot.
    #[must_use]
    pub const fn status(&self) -> &RunStatus {
        &self.progress
    }

    /// The same script shown paused at its first line, for the editor's tests.
    #[cfg(test)]
    pub(crate) fn paused(mut self) -> Self {
        self.progress = RunStatus::paused_at(self.progress.source(), 1);
        self
    }

    /// Queues validated steps, then keeps reading complete lines appended to `path`
    /// after the first `offset` bytes.
    #[must_use]
    pub fn following(steps: Vec<Step>, path: PathBuf, offset: usize) -> Self {
        Self::new(steps).with_follow(path, offset)
    }

    /// Continues this snapshot with complete lines appended after `offset` bytes.
    #[must_use]
    pub fn with_follow(mut self, path: PathBuf, offset: usize) -> Self {
        self.follow = Some(Follow {
            path,
            offset,
            next_poll: Duration::ZERO,
            idle: false,
        });
        self
    }

    /// Marks the session local-only (the `Script::local` field); set only when the
    /// network session refuses servers outside this machine's network.
    #[must_use]
    pub fn local_session(mut self, local: bool) -> Self {
        self.local = local;
        self
    }

    /// Selects input ownership without changing session or command permissions.
    #[must_use]
    pub fn input_mode(mut self, mode: InputMode) -> Self {
        self.input_mode = mode;
        self
    }

    /// The player's chosen run length. It lifts only the run's overall
    /// counts; paces, waits, input rules and Stop stay as they are.
    #[must_use]
    pub fn run_length(mut self, length: RunLength) -> Self {
        self.length = length;
        self.progress.length = length;
        if let Some(run) = &mut self.language {
            run.counted(length.counted());
        }
        self
    }

    /// Whether this frame accepts scripted input without native window focus.
    #[must_use]
    pub(crate) const fn unattended(&self) -> bool {
        match self.input_mode {
            InputMode::Attended => self.local || self.offline,
            InputMode::Background => self.owns_input,
        }
    }

    /// Background runs yield their drawn pointer and carried overlay together
    /// with their input; existing attended/local pointer behavior is retained.
    pub(crate) fn pointer_owned(&self) -> bool {
        match self.input_mode {
            InputMode::Attended => true,
            InputMode::Background => self.owns_input && !self.walking(),
        }
    }

    /// Whether this executor currently holds this exact button on this control.
    /// A released or cancelled press grants no later row action.
    pub(crate) fn pressing(&self, button: MouseButton, entity: Entity) -> bool {
        self.clicked == Some(button) && self.pressed == Some(entity)
    }

    pub(crate) fn social_click_owner(&self) -> std::sync::Arc<()> {
        self.progress.identity.clone()
    }

    /// Check this script's executor and its authority for this frame.
    pub(crate) fn social_dispatch(
        &self,
        owner: &std::sync::Arc<()>,
        online: &crate::online::OnlineState,
    ) -> Option<crate::socials::ScriptDispatch> {
        use crate::socials::ScriptDispatch;

        if self
            .progress
            .expected_world
            .as_ref()
            .is_some_and(|expected| scope::refusal(expected, online).is_some())
            || !std::sync::Arc::ptr_eq(&self.progress.identity, owner)
            || (self.input_mode == InputMode::Background && !self.owns_input)
            || !matches!(self.progress.phase, Phase::Running | Phase::Following)
        {
            return None;
        }
        match self.mode {
            RunMode::Continuous => Some(ScriptDispatch::Continue),
            RunMode::PauseRequested if self.stepped_social => Some(ScriptDispatch::OneLine),
            _ => None,
        }
    }

    pub(crate) fn chat_admission(&self) -> Option<u64> {
        self.progress
            .expected_world
            .as_ref()
            .map(|expected| expected.admission_id)
    }

    /// Whether native pointer hit testing yields to the explicit script owner.
    pub(crate) fn background_owns_input(&self) -> bool {
        matches!(self.input_mode, InputMode::Background) && self.owns_input && !self.walking()
    }

    /// A destination walk shares native chat, UI and camera input.
    pub(crate) fn walking(&self) -> bool {
        self.current
            .as_ref()
            .is_some_and(|(step, _)| walking::is_step(step))
            || (self.current.is_none()
                && self
                    .steps
                    .front()
                    .is_some_and(|step| walking::is_step(&step.step)))
    }

    /// The movement commands the script holds itself.
    pub(crate) fn acts(&self) -> &[Act] {
        &self.acts
    }

    /// Whether a `walk` step steers by a route this client chose. Its moves
    /// keep the routes' liquid guard, lava refused, where held keys and
    /// strokes move as the player's own (review K1).
    pub(crate) const fn routing(&self) -> bool {
        self.route.is_some()
    }

    /// Whether the run steers the player now: it holds a movement or turn
    /// key or act, faces them, walks or chases a route, or holds a look.
    /// Melee positioning stands down for these alone, as for a player's
    /// own input; a run that only attacks and waits leaves it be (review
    /// doc issue 16).
    pub(crate) fn steers(&self, map: &crate::keys::KeyMap) -> bool {
        let mut keys = ButtonInput::default();
        for key in self.held.iter().chain(&self.latched) {
            keys.press(*key);
        }
        let held = map.holding(&keys, &self.acts);
        self.progress.phase.active()
            && (eq_client_core::movement::keys::Act::ALL
                .into_iter()
                .any(|command| held.held(crate::keys::movement::act(command)))
                || self.facing.is_some()
                || self.guidance.is_some()
                || self.route.is_some()
                || self.following.is_some()
                || self.world_gesture.is_some())
    }

    /// Only explicit held-key actions may share the opt-in orbit controller.
    pub(crate) fn orbit_keys(
        &self,
        map: &crate::keys::KeyMap,
    ) -> eq_client_core::movement::keys::ActSet {
        use eq_client_core::movement::keys::{Act as Command, ActSet};
        let eligible = matches!(self.progress.phase, Phase::Running | Phase::Following)
            && self.route.is_none()
            && self.facing.is_none()
            && self.following.is_none()
            && self.follow.is_none()
            && self.guidance.is_none()
            && self.world_gesture.is_none()
            && self.current.as_ref().is_none_or(|(step, _)| {
                matches!(
                    step,
                    Step::Hold(..)
                        | Step::KeyDown(..)
                        | Step::KeyUp(..)
                        | Step::Wait(..)
                        | Step::Move(..)
                )
            });
        if !eligible {
            return ActSet::NONE;
        }
        let mut keys = ButtonInput::default();
        for key in self.held.iter().chain(&self.latched) {
            keys.press(*key);
        }
        let held = map.holding(&keys, &self.acts);
        let mut commands = ActSet::NONE;
        for command in Command::ALL {
            if !held.held(crate::keys::movement::act(command)) {
                continue;
            }
            match command {
                Command::StrafeLeft
                | Command::StrafeRight
                | Command::CameraLeft
                | Command::CameraRight
                | Command::TurnLeft
                | Command::TurnRight => commands.insert(command),
                _ => return ActSet::NONE,
            }
        }
        commands
    }

    /// Only authored walk/chase Forward receives the run's drop policy.
    pub(crate) fn drop_policy(&self) -> Option<(&std::sync::Arc<()>, bool)> {
        (self.progress.phase == Phase::Running
            && self.acts.contains(&Act::Forward)
            && matches!(
                self.current,
                Some((
                    Step::Chase(..)
                        | Step::Walk(..)
                        | Step::WalkObject { .. }
                        | Step::WalkPlace { .. },
                    _
                ))
            ))
        .then_some((&self.progress.identity, self.allow_drops))
    }

    /// Consume a proposal's refusal once. Direct chase gets a route attempt;
    /// an unsafe routed proposal or walk stops with its actual reason.
    pub(crate) fn drop_response(
        &mut self,
        report: Option<&(std::sync::Arc<()>, std::time::Instant, &'static str)>,
    ) -> Option<DropResponse> {
        let (identity, created, reason) = report?;
        if !self.progress.phase.active()
            || !std::sync::Arc::ptr_eq(identity, &self.progress.identity)
            || self.drop_refusal_seen == Some(*created)
        {
            return None;
        }
        self.drop_refusal_seen = Some(*created);
        if matches!(self.current, Some((Step::Chase(..), _))) && !self.chase_needs_route {
            self.chase_needs_route = true;
            self.chase_route_reason = Some(reason);
            self.route = None;
            Some(DropResponse::FindRoute)
        } else {
            Some(DropResponse::Stop(reason))
        }
    }

    /// The heading a `face` step turns the player to.
    pub(crate) const fn facing(&self) -> Option<f32> {
        self.facing
    }

    pub(crate) fn guidance(&self) -> Option<f32> {
        self.guidance.or(self.facing)
    }

    /// A script holding these movement acts and this `face` heading, as its
    /// steps would, for tests of the systems that read them.
    #[cfg(test)]
    pub(crate) fn holding_for_test(mut self, acts: Vec<Act>, facing: Option<f32>) -> Self {
        self.acts = acts;
        self.facing = facing;
        self
    }

    /// Declared key-down ownership for matched authored/native orbit fixtures.
    #[cfg(test)]
    pub(crate) fn latched_for_test(mut self, keys: Vec<KeyCode>) -> Self {
        self.progress.phase = Phase::Running;
        self.latched = keys;
        self
    }

    /// Press through the same authored keyboard path as a `hold` step.
    #[cfg(test)]
    pub(crate) fn press_keys_for_test(app: &mut App, keys: &[KeyCode]) {
        app.add_message::<bevy::input::keyboard::KeyboardInput>()
            .init_resource::<AuthoredInput>();
        let mut state = bevy::ecs::system::SystemState::<Keyboard>::new(app.world_mut());
        let mut keyboard = state.get_mut(app.world_mut()).expect("script keyboard");
        for &key in keys {
            keyboard.press(key);
        }
        state.apply(app.world_mut());
    }

    /// The same script steering by `route`, as a `walk` step's, for tests
    /// of the systems that read it.
    #[cfg(test)]
    pub(crate) fn routing_for_test(mut self, route: eq_client_core::movement::Route) -> Self {
        self.route = Some(route);
        self
    }

    #[cfg(test)]
    pub(crate) fn guidance_for_test(mut self, heading: f32) -> Self {
        self.guidance = Some(heading);
        self
    }

    #[cfg(test)]
    pub(crate) fn guide_for_test(&mut self, heading: f32) {
        self.guidance = Some(heading);
    }

    #[cfg(test)]
    pub(crate) fn drop_guard_for_test(mut self, allowed: bool, walk: bool) -> Self {
        self.allow_drops = allowed;
        self.progress.phase = Phase::Running;
        let step = if walk {
            Step::Walk(1.0, Duration::from_secs(30))
        } else {
            Step::Chase(1.0, Duration::from_secs(30))
        };
        self.current = Some((step, Duration::ZERO));
        self.acts = vec![FORWARD];
        self
    }

    /// Whether cancellation must release input before yielding the window.
    fn holding(&self) -> bool {
        !self.held.is_empty()
            || !self.latched.is_empty()
            || !self.acts.is_empty()
            || self.facing.is_some()
            || self.guidance.is_some()
            || self.clicked.is_some()
            || self.world_gesture.is_some()
    }

    /// Marks the run offline (the `Script::offline` field).
    #[must_use]
    pub fn offline_preview(mut self, offline: bool) -> Self {
        self.offline = offline;
        self
    }

    /// Queues complete appended lines; an invalid batch is skipped and logged.
    fn poll(&mut self, now: Duration) {
        let Some(follow) = &mut self.follow else {
            return;
        };
        if now < follow.next_poll {
            return;
        }
        follow.next_poll = now + FOLLOW_POLL;
        let bytes = match source::read_bytes(&follow.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::InvalidData => {
                self.progress.finish(Phase::Failed, error.to_string());
                self.follow = None;
                return;
            }
            Err(_) => return,
        };
        #[allow(clippy::naive_bytecount)]
        // Bounded 128 KiB source; no SIMD dependency for line labels.
        let first_line = bytes[..follow.offset.min(bytes.len())]
            .iter()
            .filter(|byte| **byte == b'\n')
            .count();
        let Some(fresh) = bytes.get(follow.offset..) else {
            return;
        };
        let Some(end) = fresh.iter().rposition(|byte| *byte == b'\n') else {
            if !std::mem::replace(&mut follow.idle, true) {
                info!("Script waiting for appended steps");
            }
            return;
        };
        follow.offset += end + 1;
        follow.idle = false;
        let text = String::from_utf8_lossy(&fresh[..=end]);
        let base = follow.path.parent().unwrap_or_else(|| Path::new("."));
        let parsed = if self.language.is_some() {
            // Appended actions would jump ahead of the running program's next
            // statement, so a control-flow run takes no appended lines.
            Err(AppendError::Structured(Some(1)))
        } else {
            Program::parse_append(&text, base)
        };
        match parsed {
            Ok(instructions) if self.accepted + instructions.len() <= MAX_STEPS => {
                self.accepted += instructions.len();
                self.progress.total += instructions.len();
                self.steps
                    .extend(instructions.into_iter().map(|instruction| QueuedStep {
                        step: instruction.step,
                        line: Some(first_line + instruction.line),
                    }));
                let source = String::from_utf8_lossy(&bytes[..follow.offset]);
                self.progress.source = std::sync::Arc::from(source::without_bom(&source));
            }
            Ok(_) => warn!("Ignored appended steps beyond the {MAX_STEPS}-step limit"),
            Err(AppendError::Invalid(mut error)) => {
                error.line = error.line.map(|line| first_line + line);
                warn!("Ignored appended script lines: {error}");
            }
            Err(AppendError::Structured(line)) => {
                self.progress.line = line.map(|line| first_line + line);
                let snapshot = String::from_utf8_lossy(&bytes[..follow.offset]);
                self.progress.source = std::sync::Arc::from(source::without_bom(&snapshot));
                let reason = "Follow appends accept ordinary action lines; run a complete control-flow file as a new snapshot";
                self.progress.finish(Phase::Failed, reason);
                warn!("Ignored appended script lines: {reason}");
                self.follow = None;
            }
        }
    }

    fn exhausted(&self) -> bool {
        self.steps.is_empty() && self.language.as_ref().is_none_or(language::Run::done)
    }

    /// Keep the ordinary action queue authoritative, including menu-entry retries.
    fn queue_statement(&mut self, sight: &sight::Sight, now: Duration) -> Result<(), String> {
        if self.steps.is_empty()
            && let Some(run) = &mut self.language
            && let language::Tick::Action(step) = run.tick(sight, &mut self.progress, now)?
        {
            self.steps.push_back(step);
        }
        Ok(())
    }

    fn release(&mut self, keys: &mut Keyboard, mouse: &mut ButtonInput<MouseButton>) {
        for key in self.latched.drain(..) {
            keys.release(key);
        }
        self.release_step(keys, mouse);
    }

    fn release_step(&mut self, keys: &mut Keyboard, mouse: &mut ButtonInput<MouseButton>) {
        self.world_gesture = None;
        for key in self.held.drain(..) {
            if !self.latched.contains(&key) {
                keys.release(key);
            }
        }
        self.acts.clear();
        self.facing = None;
        self.guidance = None;
        // The scene reads the real pointer again from the next frame
        // (`lease_scene`).
        self.scene = None;
        self.release_button(keys, mouse);
    }

    /// Lets go of the mouse button a click pressed, if it still holds it.
    fn release_button(&mut self, keys: &mut Keyboard, mouse: &mut ButtonInput<MouseButton>) {
        if let Some(button) = self.clicked.take() {
            // A genuine press of the same button belongs to the user now.
            if !keys.native_button(button) {
                keys.mark_pointer(button, self.pressed, false);
                mouse.release(button);
            }
        }
        self.pressed = None;
    }

    fn checked_scope(
        &self,
        online: &crate::online::OnlineState,
    ) -> Result<Option<safeguards::Stage>, String> {
        if let Some(crossing) = &self.crossing {
            return crossing.stage(online).map(Some).map_err(str::to_owned);
        }
        self.progress
            .expected_world
            .as_ref()
            .and_then(|expected| scope::refusal(expected, online))
            .or_else(|| {
                self.world_gesture
                    .as_ref()
                    .and_then(|gesture| gesture.refusal(online))
            })
            .map_or(Ok(None), Err)
    }

    /// Cancels a synthetic press before releasing it, so cancellation cannot click.
    fn cancel_press(&self, buttons: &mut Buttons, commands: &mut Commands) {
        cancel_pointer_presses(
            self.clicked.zip(self.pressed).into_iter().collect(),
            buttons,
            commands,
        );
    }

    fn stop(&mut self, keys: &mut Keyboard, mouse: &mut ButtonInput<MouseButton>, reason: &str) {
        self.release(keys, mouse);
        self.clear_world_step();
        self.crossing = None;
        self.steps.clear();
        self.language = None;
        self.follow = None;
        self.progress.finish(Phase::Failed, reason);
        info!("Script stopped: {reason}");
    }

    /// Forget only work and UI targets belonging to the previous world.
    fn clear_world_step(&mut self) {
        self.current = None;
        self.hovering = None;
        self.pointed = None;
        self.menu_opening = None;
        self.following = None;
        self.door_wait = None;
        self.quiet = None;
        self.search_frames = None;
        self.chase_seen = None;
        self.owns_input = false;
        self.allow_drops = false;
        self.route = None;
        self.walk_scope = None;
        self.walk_generation = None;
        self.walk_waiting = None;
        self.walk_camera_pause = None;
        self.place = None;
        self.place_lookup = None;
        self.glide = None;
        self.scrolling = None;
        self.notch = None;
        self.awaited = None;
        self.chase_actor = None;
        self.chase_needs_route = false;
        self.chase_edges = chase_route::Edges::Grounded;
        self.chase_route_reason = None;
        self.drop_refusal_seen = None;
        self.approached = None;
    }

    /// Retains the outcome after releasing the active executor resource.
    fn retire(&self, commands: &mut Commands) {
        commands.insert_resource(self.progress.clone());
        commands.remove_resource::<Self>();
    }

    /// Resumes without charging an explicit boundary pause against the run limit.
    fn resume(&mut self, now: Duration, mode: RunMode) {
        if let RunMode::Paused(since) = self.mode {
            if let Some(started) = &mut self.started {
                *started += now.saturating_sub(since);
            }
            self.progress.event("Resumed");
            info!("Script resumed");
        }
        self.mode = mode;
        self.progress.phase = Phase::Running;
    }

    /// Pause before the next statement when a breakpoint, Run to cursor,
    /// Step out or Step over asks for it. Linear and structured runs share
    /// this check: the next statement is the queued action's line, or the
    /// program's. Every caller has released input.
    fn breakpoint(&mut self, now: Duration) -> bool {
        // A menu entry that waits for its menu has already passed the check.
        if self.menu_opening.is_some() {
            return false;
        }
        let edge = self.language.as_mut().and_then(language::Run::take_edge);
        let next = match self.steps.front() {
            Some(step) => step.line,
            None => self.language.as_ref().and_then(language::Run::next_line),
        };
        let skip = self.debug.skip.take();
        let depth = self.language.as_ref().map_or(0, language::Run::depth);
        let left = self.debug.out.as_ref().is_some_and(|out| match out {
            Out::Block(range, at) => {
                depth < *at
                    || (depth == *at
                        && self
                            .language
                            .as_ref()
                            .is_some_and(|run| !range.contains(&run.position())))
            }
            Out::Call(at) => depth < *at,
        });
        // Step over waits for its call to start, then for it to return.
        if let Some(over) = &mut self.debug.over
            && depth > over.depth
        {
            over.entered = true;
        }
        let over = self
            .debug
            .over
            .is_some_and(|over| over.entered && depth <= over.depth);
        let left_reason = match self.debug.out {
            Some(Out::Call(_)) => "Stepped out of call",
            _ => "Stepped out of block",
        };
        let (line, reason) =
            if let Some(line) = edge.filter(|line| self.progress.breakpoints.contains(line)) {
                (line, "Paused at breakpoint")
            } else if let Some(line) = next.filter(|_| left) {
                (line, left_reason)
            } else if let Some(line) = next.filter(|_| over) {
                (line, "Stepped over call")
            } else if let Some(line) = [edge, next]
                .into_iter()
                .flatten()
                .find(|line| skip != Some(*line) && self.debug.run_to == Some(*line))
            {
                // An else or def line is reached by its edge; any other line
                // as the next statement. The line paused at is left first.
                self.debug.run_to = None;
                (line, "Paused at cursor")
            } else if let Some(line) =
                next.filter(|line| skip != Some(*line) && self.progress.breakpoints.contains(line))
            {
                (line, "Paused at breakpoint")
            } else {
                return false;
            };
        // Any pause ends a Step out or over that was under way.
        self.debug.out = None;
        self.debug.over = None;
        self.debug.skip = Some(line);
        self.mode = RunMode::Paused(now);
        self.progress.phase = Phase::Paused;
        self.paused_line(line);
        self.progress.event(format!("{reason}, line {line}"));
        true
    }

    /// Mark the paused line. The innermost call shows it too, so the call
    /// stack and the source marker agree, also on a def line.
    fn paused_line(&mut self, line: usize) {
        self.progress.line = Some(line);
        if let Some((_, at)) = self
            .progress
            .flow
            .as_mut()
            .and_then(|flow| flow.calls.last_mut())
        {
            *at = line;
        }
    }

    /// Inside a call, run until it returns to its caller. Otherwise run until
    /// the innermost block around the next statement is left; with no block
    /// around it, run on to the end or the next breakpoint.
    fn step_out(&mut self, now: Duration) {
        self.debug.out = self.language.as_ref().and_then(|run| match run.depth() {
            0 => run.innermost_block().map(|range| Out::Block(range, 0)),
            depth => Some(Out::Call(depth)),
        });
        self.resume(now, RunMode::Continuous);
    }

    /// Run one statement; a call runs to its return, pausing at the next
    /// statement after it unless a breakpoint inside comes first.
    fn step_over(&mut self, now: Duration) {
        let depth = self
            .language
            .as_ref()
            .filter(|run| self.steps.is_empty() && run.calls_next())
            .map(language::Run::depth);
        match depth {
            Some(depth) => {
                self.debug.over = Some(Over {
                    depth,
                    entered: false,
                });
                self.resume(now, RunMode::Continuous);
            }
            None => self.resume(now, RunMode::OneStep),
        }
    }

    /// Returns whether another action may start, after transient step cleanup.
    fn advance(&mut self, now: Duration) -> bool {
        match self.mode {
            RunMode::Continuous => true,
            RunMode::OneStep => {
                self.mode = RunMode::PauseRequested;
                true
            }
            // With nothing left to run, the run finishes instead of pausing.
            RunMode::PauseRequested
                if self.steps.is_empty()
                    && self.language.as_ref().is_none_or(language::Run::done) =>
            {
                self.mode = RunMode::Continuous;
                true
            }
            // A call's implicit return is no statement: pause after it, at
            // the caller's next one.
            RunMode::PauseRequested
                if self.steps.is_empty()
                    && self
                        .language
                        .as_ref()
                        .is_some_and(|run| run.next_line().is_none()) =>
            {
                true
            }
            RunMode::PauseRequested => {
                self.mode = RunMode::Paused(now);
                self.progress.phase = Phase::Paused;
                // The paused view marks the statement that runs next. An
                // else or def entered on the way is passed already.
                let next = match self.steps.front() {
                    Some(step) => step.line,
                    None => self.language.as_mut().and_then(|run| {
                        run.take_edge();
                        run.next_line()
                    }),
                };
                if let Some(line) = next {
                    self.paused_line(line);
                }
                // As after a breakpoint, the line paused at runs on resume.
                self.debug.skip = next;
                self.progress.event("Paused between actions");
                false
            }
            RunMode::Paused(_) => false,
        }
    }
}

/// Copies observable progress without requiring the editor to inspect executor internals.
#[allow(clippy::needless_pass_by_value)]
pub(super) fn observe(script: Option<Res<Script>>, mut status: ResMut<RunStatus>) {
    if let Some(script) = script {
        // Follow mode can extend the source without replacing this execution.
        if !std::sync::Arc::ptr_eq(&status.identity, &script.progress.identity)
            || !std::sync::Arc::ptr_eq(&status.source, &script.progress.source)
            || status.revision != script.progress.revision
        {
            *status = script.progress.clone();
        } else {
            status.phase = script.progress.phase;
            status.elapsed = script.progress.elapsed;
            status.total = script.progress.total;
            // Dots changed from the editor while paused show at once.
            if !std::sync::Arc::ptr_eq(&status.breakpoints, &script.progress.breakpoints) {
                status.breakpoints = script.progress.breakpoints.clone();
            }
        }
    }
}

type Buttons<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut Interaction,
        &'static InheritedVisibility,
        Option<&'static super::inventory::SlotButton>,
        Has<super::spellbook::ScribeCursor>,
        (
            Has<super::inventory::StoreCursor>,
            Option<&'static super::inventory::destruction::Action>,
            Has<super::inventory::ground_drop::DropButton>,
        ),
        (
            Option<&'static super::spellbook::BookEntry>,
            Option<&'static super::spellbook::BookPlace>,
            (
                Option<&'static super::spellbook::TurnsPages>,
                Option<&'static super::book_delete::Action>,
            ),
            Option<&'static super::hud::SpellGem>,
            Option<&'static super::hud::hotbar::Slot>,
        ),
        Option<&'static super::spellbook::GemChoice>,
        Option<&'static super::trade::Action>,
        Option<&'static super::inventory::colors::Action>,
        (
            Has<super::give::GiveButton>,
            Option<&'static super::character_select::Action>,
            Option<&'static super::chat::TabButton>,
        ),
        (
            Option<&'static super::coins::CoinBox>,
            Option<&'static super::inventory::SplitAction>,
            Option<&'static super::skinned::scrollbar::ScrollArrow>,
            Has<super::skinned::AmountBox>,
        ),
        (
            Option<&'static super::windows::SelectorButton>,
            Option<&'static super::skinned::SkinTab>,
            Option<&'static super::abilities::AbilityButton>,
            Has<super::skinned::AttackButton>,
            Option<&'static super::skinned::SlashButton>,
            Option<&'static super::options::OptionCheckbox>,
            Has<super::group::JoinButton>,
            Option<&'static super::options::FilterButton>,
        ),
        (
            Option<&'static super::skinned::SkinSlider>,
            Option<&'static super::skinned::DropDown>,
            Option<&'static super::skinned::DropDownChoice>,
            (
                (
                    Option<&'static super::training::SkillRow>,
                    Has<super::training::TrainButton>,
                    Option<&'static super::skinned::Closes>,
                    Option<&'static super::confirm::AnswerButton>,
                    Option<&'static super::skinned::TitleBox>,
                ),
                Option<&'static super::reading::PageButton>,
                Option<&'static super::tradeskills::CombineButton>,
                (
                    Option<&'static super::map::MapButton>,
                    super::map::MapParts,
                    Has<super::map::find::EndFind>,
                ),
                (
                    Option<&'static super::raid::RaidRow>,
                    Option<&'static super::raid::RaidAction>,
                    Option<&'static super::skinned::Shows>,
                    Option<&'static super::skinned::SkinId>,
                    (
                        Option<&'static super::tracking::TrackRow>,
                        Has<super::tracking::TrackButton>,
                        Option<&'static super::abilities::picker::PickRow>,
                    ),
                    Option<&'static super::report_windows::ReportBox>,
                ),
            ),
        ),
    ),
>;

/// Where the pointer is over each slider, which a scripted press sets.
type Pointers<'w, 's> = Query<'w, 's, &'static mut bevy::ui::RelativeCursorPosition>;

/// Every UI node's display and parent: a closed window is only left out of
/// the layout, so its buttons keep their visibility.
type Layout<'w, 's> = Query<
    'w,
    's,
    (
        &'static Node,
        Option<&'static ChildOf>,
        Option<&'static bevy::ui::ComputedStackIndex>,
    ),
>;

/// What a step drives besides the world: chat, window moves, the front end,
/// sounds and the EQ menu's state.
type Services<'w> = (
    ResMut<'w, super::chat::ChatState>,
    ResMut<'w, super::windows::Moves>,
    ResMut<'w, super::login::FrontEnd>,
    ResMut<'w, super::sounds::Sounds>,
    Res<'w, super::windows::menu::Menu>,
    ResMut<'w, super::windows::Shown>,
    ResMut<'w, super::items::ItemState>,
);

type Observed<'w> = (
    Res<'w, super::hud::HudState>,
    ResMut<'w, crate::outbox::Outbox>,
    ResMut<'w, super::trade::TradeState>,
    Res<'w, super::combat::CombatState>,
    Res<'w, super::motion::Controls>,
    Option<Res<'w, crate::loading::Loading>>,
    Option<Res<'w, super::doors::Hinges>>,
    Option<Res<'w, super::zone_navmesh::ZoneNavMesh>>,
    Option<Res<'w, crate::spellbook::SpellNames>>,
    Option<Res<'w, crate::options::OptionsState>>,
    Option<Res<'w, crate::confirm::Asked>>,
    Option<Res<'w, crate::breath::State>>,
    Option<Res<'w, crate::projectiles::Flights>>,
    Option<Res<'w, crate::socials::State>>,
    Option<Res<'w, crate::options::MovementSync>>,
    (
        Option<Res<'w, crate::abilities::Choices>>,
        Option<Res<'w, crate::abilities::picker::Picker>>,
        Option<Res<'w, crate::keys::Typing>>,
        Option<Res<'w, crate::report_windows::ReportWindows>>,
        Option<Res<'w, crate::select_preview::Preview>>,
    ),
);

type Input<'w, 's> = (Keyboard<'w, 's>, ResMut<'w, ButtonInput<MouseButton>>);

type DriverContext<'w, 's> = (
    Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    Option<Res<'w, super::ViewerSettings>>,
    Option<ResMut<'w, RunControl>>,
    Query<'w, 's, Has<super::camera::FreeCamera>, With<super::OrbitCamera>>,
    crate::real_clock::RealClock<'w>,
    Option<ResMut<'w, control::Bridge>>,
    Query<
        'w,
        's,
        (
            &'static crate::dialogs::note::Field,
            &'static mut bevy::text::EditableText,
        ),
    >,
    crate::raid::details::Editors<'w, 's>,
    Option<Res<'w, crate::hud::messages::Messages>>,
);

/// The keyboard as a script presses it: each press and release sets the
/// key's state and sends the typed key the window would, so what reads
/// typed keys (the chat line, the login boxes) takes a scripted key as it
/// takes a real one.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct Keyboard<'w, 's> {
    trace: Option<Res<'w, crate::button_trace::Frame>>,
    state: ResMut<'w, ButtonInput<KeyCode>>,
    typed: MessageWriter<'w, bevy::input::keyboard::KeyboardInput>,
    window: Query<'w, 's, Entity, With<PrimaryWindow>>,
    background: Option<ResMut<'w, input::BackgroundInput>>,
    authored: Option<ResMut<'w, AuthoredInput>>,
}

impl Keyboard<'_, '_> {
    fn press(&mut self, key: KeyCode) {
        if !self.state.pressed(key) {
            self.send(key, bevy::input::ButtonState::Pressed);
        }
        self.state.press(key);
    }

    fn release(&mut self, key: KeyCode) {
        if self
            .background
            .as_ref()
            .is_some_and(|state| state.keys.contains(&key))
        {
            return;
        }
        if self.state.pressed(key) {
            self.send(key, bevy::input::ButtonState::Released);
        }
        self.state.release(key);
    }

    fn send(&mut self, key_code: KeyCode, state: bevy::input::ButtonState) {
        let shift = self
            .state
            .any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
        let chorded = self.state.any_pressed([
            KeyCode::ControlLeft,
            KeyCode::ControlRight,
            KeyCode::AltLeft,
            KeyCode::AltRight,
        ]);
        let (logical_key, text) = parse::typed(key_code, shift, chorded);
        let id = self.typed.write(bevy::input::keyboard::KeyboardInput {
            key_code,
            logical_key,
            state,
            // A release types nothing.
            text: text.filter(|_| state.is_pressed()).map(Into::into),
            repeat: false,
            window: self.window.single().unwrap_or(Entity::PLACEHOLDER),
        });
        if let Some(background) = &mut self.background {
            background.authored(id);
        }
        if let Some(authored) = &mut self.authored {
            authored.typed.insert(id);
            authored.sent.insert(key_code);
            if state.is_pressed() {
                authored.keys.insert(key_code);
            }
        }
    }

    fn mark_pointer(&mut self, button: MouseButton, target: Option<Entity>, down: bool) {
        if let Some(trace) = &self.trace {
            trace.edge("authored", button, button, down, target);
        }
        if let Some(authored) = &mut self.authored {
            authored.buttons.insert(button);
            authored.left_button |= button == MouseButton::Left;
            authored
                .pointer_targets
                .extend(target.map(|target| (button, target)));
        }
    }

    fn native_button(&self, button: MouseButton) -> bool {
        self.background
            .as_ref()
            .is_some_and(|state| state.buttons.contains(&button))
    }

    /// A backend focus-loss reset must not retrigger held actions or type text.
    fn restore(&mut self, held: &[KeyCode]) {
        for &key in held {
            if !self.state.pressed(key) {
                self.state.press(key);
                self.state.clear_just_pressed(key);
                self.state.clear_just_released(key);
            }
        }
    }
}

/// A new world observation can arrive between `PreUpdate` injection and `Update`'s
/// input handlers. Withdraw synthetic edges and typed presses before those
/// handlers can reinterpret them in a different admission/zone.
#[allow(clippy::needless_pass_by_value)]
pub(super) fn guard_scope(
    mut commands: Commands,
    script: Option<ResMut<Script>>,
    online: Res<crate::online::OnlineState>,
    (mut keys, mut mouse): Input,
    mut buttons: Buttons,
    real: crate::real_clock::RealClock,
) {
    let Some(mut script) = script else { return };
    let scope = script.checked_scope(&online);
    let changing = matches!(
        scope,
        Ok(Some(
            safeguards::Stage::Transfer | safeguards::Stage::Destination(_)
        ))
    );
    let scope_error = scope.err();
    let reason = scope_error.clone().or_else(|| {
        let transferring = script
            .crossing
            .as_ref()
            .is_some_and(|crossing| crossing.transferring(&online));
        script
            .guards
            .refusal(&online, real.now(), transferring)
            .map(str::to_owned)
    });
    if reason.is_none() && !changing {
        return;
    }
    let pointer_presses = script
        .clicked
        .zip(script.pressed)
        .into_iter()
        .chain(
            keys.authored
                .as_ref()
                .into_iter()
                .flat_map(|authored| authored.pointer_targets.iter().copied()),
        )
        .collect();
    cancel_pointer_presses(pointer_presses, &mut buttons, &mut commands);
    if let Some(reason) = &reason {
        script.progress.scope_refused = scope_error.is_some();
        script.stop(&mut keys, &mut mouse, reason);
    } else {
        script.release(&mut keys, &mut mouse);
        script.clear_world_step();
        if let Some(crossing) = &mut script.crossing {
            crossing.release_source();
        }
    }
    if let Some(authored) = &keys.authored {
        for key in &authored.keys {
            keys.state.clear_just_pressed(*key);
            keys.state.clear_just_released(*key);
        }
        for button in &authored.buttons {
            if !keys.native_button(*button) {
                mouse.reset(*button);
            }
        }
        let typed = authored.typed.clone();
        commands.queue(move |world: &mut World| {
            let mut messages =
                world.resource_mut::<Messages<bevy::input::keyboard::KeyboardInput>>();
            let mut cursor = messages.get_cursor();
            for (message, id) in cursor.read_mut_with_id(&mut messages) {
                if typed.contains(&id) {
                    message.state = bevy::input::ButtonState::Released;
                    message.text = None;
                }
            }
        });
    }
    if reason.is_some() {
        script.retire(&mut commands);
    }
}

/// The click rules can also contain unrelated native input from `PreUpdate`.
/// Withdraw only each authored button/target, including a release this frame
/// whose active `Script::pressed` slot has already been cleared.
fn cancel_pointer_presses(
    presses: Vec<(MouseButton, Entity)>,
    buttons: &mut Buttons,
    commands: &mut Commands,
) {
    if presses.is_empty() {
        return;
    }
    for (_, target) in &presses {
        if let Ok((_, mut interaction, ..)) = buttons.get_mut(*target) {
            *interaction = Interaction::None;
        }
    }
    commands.queue(move |world: &mut World| {
        for (button, target) in presses {
            if let Ok(mut entity) = world.get_entity_mut(target) {
                entity.remove::<crate::tooltip::ScriptPressed>();
            }
            if button == MouseButton::Left {
                if let Some(mut button) = world.get_resource_mut::<crate::clicks::LeftButton>() {
                    button.claim(target);
                }
                if let Some(mut presses) =
                    world.get_resource_mut::<crate::hud::hotbar::carry::Presses>()
                {
                    presses.cancel_target(target);
                }
            } else if button == MouseButton::Right {
                if let Some(mut inventory) =
                    world.get_resource_mut::<crate::inventory::InventoryState>()
                {
                    inventory.cancel_right_press(target);
                }
                if let Some(mut trade) = world.get_resource_mut::<crate::trade::TradeState>() {
                    trade.cancel_loot_press(target);
                }
                if let Some(mut press) = world.get_resource_mut::<crate::hud::GemPress>() {
                    press.cancel_target(target);
                }
                if let Some(mut press) = world.get_resource_mut::<crate::buffs::BuffPress>() {
                    press.cancel_target(target);
                }
            }
        }
    });
}

/// Runs after Bevy's keyboard and UI focus updates so injected input is seen this frame.
#[allow(
    clippy::needless_pass_by_value,
    clippy::too_many_arguments,
    clippy::too_many_lines
)]
pub(super) fn drive(
    mut commands: Commands,
    time: Res<Time<Real>>,
    script: Option<ResMut<Script>>,
    input: Input,
    mut online: ResMut<super::online::OnlineState>,
    (mut chat, mut moves, mut front, mut sounds, menu, mut shown, mut item): Services,
    mut observed: Observed,
    players: Query<&Transform, With<super::Player>>,
    bodies: Query<&super::PlayerBody, With<super::Player>>,
    (collision, bare_terrain): (
        Option<Res<super::Collision>>,
        Option<Res<crate::scene_collision::BareTerrain>>,
    ),
    mut cameras: Query<&mut super::OrbitCamera>,
    (mut buttons, layout, mut pointers, needs, mut aim, mut scene): (
        Buttons,
        Layout,
        Pointers,
        Query<&crate::outbox::Needs>,
        pointer::Aim,
        Option<ResMut<crate::target::ScenePointer>>,
    ),
    (
        windows,
        settings,
        mut control,
        detached_camera,
        real,
        mut bridge,
        mut inspect_editors,
        mut raid_editors,
        messages,
    ): DriverContext,
    mut focus: MessageReader<bevy::window::WindowFocused>,
    mut reported_focus: Local<Option<(Entity, bool)>>,
    mut exit: MessageWriter<AppExit>,
) {
    // Observe focus even between runs. A script started from the workbench
    // must not wait for another focus event from an already focused window.
    for event in focus.read().filter(|event| windows.contains(event.window)) {
        *reported_focus = Some((event.window, event.focused));
    }
    let (mut keys, mut mouse) = input;
    if let Some(authored) = &mut keys.authored {
        **authored = AuthoredInput::default();
    }
    let Some(mut script) = script else {
        return;
    };
    let client = settings.map_or_else(Default::default, |settings| settings.0.installed_client);
    // Plain borrows of the fields, so a walk can hold its route and note
    // where it heads at once.
    let script = &mut *script;
    // Lines from before the run are never news to it.
    script.text_mark.get_or_insert(chat.history.revision());
    if let Some(gesture) = &mut script.world_gesture {
        gesture.clear_frame();
    }
    script.stepped_social = false;
    let now = time.elapsed();
    match script.drop_response(observed.4.sample.script_drop_refused.as_ref()) {
        Some(DropResponse::FindRoute) => script.release_step(&mut keys, &mut mouse),
        Some(DropResponse::Stop(reason)) => {
            script.stop(&mut keys, &mut mouse, reason);
            return;
        }
        None => (),
    }
    if !script.progress.phase.active() {
        script.release(&mut keys, &mut mouse);
        script.retire(&mut commands);
        return;
    }
    if online.enabled && online.world().connected() {
        script.session = RunSession::Admitted;
    }
    if script.session == RunSession::Admitted && online.world().ended() {
        script.cancel_press(&mut buttons, &mut commands);
        script.stop(&mut keys, &mut mouse, "Session ended");
        script.retire(&mut commands);
        return;
    }
    // Dots set or cleared in the editor while paused apply from the next check.
    if let Some(lines) = control
        .as_mut()
        .and_then(|control| control.take_breakpoints())
    {
        script.progress.breakpoints = std::sync::Arc::new(lines);
    }
    if let Some(request) = control
        .as_mut()
        .and_then(|control| control.take_for(script.status().run()))
    {
        match request {
            Request::Stop => {
                script.cancel_press(&mut buttons, &mut commands);
                script.stop(&mut keys, &mut mouse, "Stopped by user");
                script.progress.phase = Phase::Stopped;
                script.retire(&mut commands);
                return;
            }
            Request::Pause => {
                if !matches!(script.mode, RunMode::Paused(_) | RunMode::PauseRequested) {
                    script.mode = RunMode::PauseRequested;
                    script.progress.phase = Phase::Pausing;
                    info!("Script pause requested");
                }
            }
            Request::Resume => script.resume(now, RunMode::Continuous),
            Request::Step if matches!(script.mode, RunMode::Paused(_)) => {
                script.step_over(now);
            }
            Request::StepInto if matches!(script.mode, RunMode::Paused(_)) => {
                script.resume(now, RunMode::OneStep);
            }
            Request::StepOut if matches!(script.mode, RunMode::Paused(_)) => {
                script.step_out(now);
            }
            Request::RunTo(line) if matches!(script.mode, RunMode::Paused(_)) => {
                script.debug.run_to = Some(line);
                script.resume(now, RunMode::Continuous);
            }
            Request::Step | Request::StepInto | Request::StepOut | Request::RunTo(_) => (),
        }
    }
    // Check the same world used by this dispatch, before restoring any held
    // input, releasing a click to its handler, or advancing a wait/loop. A
    // condition in script source cannot bind the action in a later frame.
    let crossing_stage = match script.checked_scope(&online) {
        Ok(stage) => stage,
        Err(reason) => {
            script.cancel_press(&mut buttons, &mut commands);
            script.progress.scope_refused = true;
            script.stop(&mut keys, &mut mouse, &reason);
            script.retire(&mut commands);
            return;
        }
    };
    let transferring = script
        .crossing
        .as_ref()
        .is_some_and(|crossing| crossing.transferring(&online));
    if let Some(reason) = script.guards.refusal(&online, real.now(), transferring) {
        script.cancel_press(&mut buttons, &mut commands);
        script.stop(&mut keys, &mut mouse, reason);
        script.retire(&mut commands);
        return;
    }
    if !matches!(script.mode, RunMode::Paused(_)) {
        if script.started.is_none() {
            script.relocation_seen = online
                .world()
                .last_same_zone_relocation()
                .map(|(revision, relocation)| (relocation.session_id, revision));
        }
        let started = *script.started.get_or_insert(now);
        script.progress.elapsed = now.saturating_sub(started);
        if script
            .length
            .runtime()
            .is_some_and(|runtime| now.saturating_sub(started) > runtime)
        {
            script.cancel_press(&mut buttons, &mut commands);
            script.stop(&mut keys, &mut mouse, "maximum runtime reached");
            script.retire(&mut commands);
            return;
        }
    }
    if let (Some(crossing), Some(stage)) = (&script.crossing, crossing_stage) {
        if now >= crossing.deadline {
            script.cancel_press(&mut buttons, &mut commands);
            script.stop(&mut keys, &mut mouse, "cross_zone timed out");
            return;
        }
        match stage {
            safeguards::Stage::Source if !crossing.waiting => (),
            safeguards::Stage::Source => return,
            stage => {
                script.cancel_press(&mut buttons, &mut commands);
                script.release(&mut keys, &mut mouse);
                script.clear_world_step();
                if let Some(crossing) = &mut script.crossing {
                    crossing.release_source();
                }
                if let safeguards::Stage::Destination(scope) = stage
                    && let Some(player) = online.world().player()
                    && !observed.5.as_ref().is_some_and(|loading| loading.covered())
                {
                    script.guards.arrived(&scope, player.position.z, real.now());
                    script.progress.expected_world = Some(scope);
                    script.crossing = None;
                }
                return;
            }
        }
    }
    // The session's chat pace held a line sent since this run last chatted:
    // that step failed, as a refused send does (6.523). The pace is the
    // character's, so the line may be one typed meanwhile; the run's next
    // chat would meet the same wait.
    if let Some((_, reason)) = chat
        .paced
        .take_if(|(at, _)| script.chatted.is_some_and(|(chatted, _)| *at >= chatted))
    {
        script
            .progress
            .at_line(script.chatted.and_then(|(_, line)| line));
        script.stop(&mut keys, &mut mouse, &reason);
        script.retire(&mut commands);
        return;
    }
    if matches!(script.mode, RunMode::Paused(_)) {
        script.owns_input = false;
        script.last_frame = Some(now);
        return;
    }
    if let Some(last) = script.last_frame.replace(now)
        && now.saturating_sub(last) >= SLOW_FRAME
    {
        let ms = now.saturating_sub(last).as_secs_f32() * 1000.0;
        let walking = script.route.is_some();
        let searching = script
            .route
            .as_ref()
            .is_some_and(eq_client_core::movement::Route::is_searching);
        // The frame just ended was this one since the walk's search began;
        // with `searching` false, it was the frame that took the result.
        let search_frame = script.search_frames.map(|frames| frames.count);
        info!(ms, walking, searching, ?search_frame, "Script slow frame");
    }
    // A finished run only releases its own input. A native button may remain held.
    if script.current.is_none() && script.follow.is_none() && script.exhausted() {
        script.progress.complete_step();
        script.release(&mut keys, &mut mouse);
        script.progress.finish(Phase::Completed, "Script finished");
        script.retire(&mut commands);
        info!("Script finished");
        return;
    }
    let window = windows.single().ok();
    let native_busy = script.input_mode == InputMode::Background
        && keys.background.as_ref().is_none_or(|state| state.busy());
    if script.input_mode == InputMode::Background {
        script.owns_input = !native_busy || script.walking();
        if script.owns_input {
            keys.restore(&script.held);
            keys.restore(&script.latched);
        } else {
            if script.holding() {
                script.cancel_press(&mut buttons, &mut commands);
                script.stop(
                    &mut keys,
                    &mut mouse,
                    "native input reclaimed the background window",
                );
                script.retire(&mut commands);
                return;
            }
            if script
                .current
                .as_ref()
                .map(|(step, _)| step)
                .or_else(|| script.steps.front().map(|queued| &queued.step))
                .is_some_and(|step| !input::independent(step))
            {
                script.progress.phase = Phase::WaitingForInput;
                return;
            }
        }
    }
    if script.current.is_none() {
        script.progress.complete_step();
        if script.follow.is_some() && script.mode == RunMode::PauseRequested {
            script.advance(now);
            script.release(&mut keys, &mut mouse);
            return;
        }
    }
    script.progress.phase = if script.mode == RunMode::PauseRequested {
        Phase::Pausing
    } else {
        Phase::Running
    };
    if script.current.is_none() && script.exhausted() {
        script.poll(now);
        if !script.progress.phase.active() {
            script.release(&mut keys, &mut mouse);
            script.retire(&mut commands);
            return;
        }
        if script.steps.is_empty() {
            script.progress.phase = Phase::Following;
            return;
        }
    }
    if !may_run(
        script.unattended() || native_busy,
        reported_focus
            .filter(|(window, _)| windows.contains(*window))
            .map(|(_, focused)| focused),
        window.is_some_and(|window| window.focused),
    ) {
        if script.holding() {
            script.cancel_press(&mut buttons, &mut commands);
            script.stop(
                &mut keys,
                &mut mouse,
                "window lost focus while holding input",
            );
        } else {
            if !script.paused {
                info!("Script paused until the client window is focused");
            }
            script.paused = true;
            script.progress.phase = Phase::WaitingForFocus;
        }
        return;
    }
    if std::mem::take(&mut script.paused) {
        // Regaining focus or input does not cancel a requested boundary pause.
        info!("Script input available again");
    }
    // The focus system clears a hover no pointer is over; a hovered control
    // stays hovered.
    if script.pointer_owned()
        && let Some(entity) = script.hovering
        && let Ok((_, mut interaction, ..)) = buttons.get_mut(entity)
    {
        interaction.set_if_neq(Interaction::Hovered);
    }
    // A click on a thing in the scene runs frame by frame through the
    // scene's own pick, until it is done.
    if script.scene.is_some()
        && let Some((step, began)) = script.current.clone()
    {
        let Some(scene) = scene.as_deref_mut() else {
            script.stop(&mut keys, &mut mouse, "the scene is not drawn");
            return;
        };
        // The thing must still be the one reported, every frame up to the
        // last release: an id reused mid-click is refused, not clicked.
        let named = match &step {
            Step::Click(target) | Step::RightClick(target) | Step::ClickWith { target, .. } => {
                scene_thing(*target, online.world())
            }
            _ => None,
        };
        if let Some(Err(reason)) = named {
            script.stop(&mut keys, &mut mouse, reason);
            return;
        }
        match scene_frame(
            script,
            (&step, began, now),
            (&mut keys, &mut mouse),
            (&mut aim, &mut commands),
            scene,
        ) {
            Ok(true) => script.current = None,
            Ok(false) => {}
            Err(reason) => script.stop(&mut keys, &mut mouse, &reason),
        }
        return;
    }
    // One-frame presses and clicks are released on the frame after they were pressed.
    if matches!(
        script.current,
        Some((
            Step::Press(_)
                | Step::Select(_)
                | Step::Click(_)
                | Step::RightClick(_)
                | Step::ClickWith { .. },
            _
        ))
    ) && (!script.held.is_empty() || script.clicked.is_some())
    {
        // Bevy marks the control under the pointer hovered as the button is
        // let go, and the hold rule clicks a control only then.
        if let Some(entity) = script.pressed
            && let Ok((_, mut interaction, ..)) = buttons.get_mut(entity)
        {
            interaction.set_if_neq(Interaction::Hovered);
        }
        if matches!(
            script.current,
            Some((Step::Click(ClickTarget::Button("selector", "EQButton")), _))
        ) && let Some(MenuOpening::Clicking(target)) = script.menu_opening
        {
            // The click's pointer wait and glide have their own bounds.
            // The response budget starts only now, before this frame's
            // ordinary click/menu handlers observe the release.
            script.menu_opening = Some(MenuOpening::Released { target, since: now });
        }
        let menu_entry = script
            .current
            .as_ref()
            .is_some_and(|(step, _)| entry_target(step).is_some());
        if matches!(script.current, Some((Step::ClickWith { .. }, _))) && !menu_entry {
            // A person lets go of the button before the modifiers: the
            // control a release clicks reads them still held, and they go
            // up the frame after, as a one-frame press does.
            script.release_button(&mut keys, &mut mouse);
            script.current = Some((Step::Press(script.held.clone()), now));
            return;
        }
        let social_button = matches!(
            script.current,
            Some((Step::Click(ClickTarget::Button("actions-window", id))
                | Step::ClickWith {target: ClickTarget::Button("actions-window",id), ..}, _))
                if id.starts_with("ASP_SocialButton")
        );
        script.release_step(&mut keys, &mut mouse);
        script.current = None;
        if social_button {
            // Deliver the release before another instruction retires this executor.
            script.stepped_social =
                matches!(script.mode, RunMode::PauseRequested | RunMode::OneStep);
            return;
        }
        if menu_entry {
            // The entry's release reaches its handler later this frame.
            // Dispatching another entry now would see the old open menu.
            return;
        }
    }
    if let Some((step, since)) = script.current.clone() {
        let elapsed = now.saturating_sub(since);
        // Scribing and combining start server operations that may consume items.
        // The worker's preceding local moves must be submitted first;
        // successive slot/store/split clicks use the world's local projection.
        if matches!(
            step,
            Step::Click(ClickTarget::Scribe | ClickTarget::Combine(_))
        ) && online.world().inventory_moves_pending()
            && script.clicked.is_none()
        {
            if elapsed > MAX_WAIT {
                script.stop(&mut keys, &mut mouse, "queued item move did not finish");
            }
            return;
        }
        let done = match &step {
            Step::Wait(duration) => elapsed >= *duration,
            Step::WithDrops(allowed) => {
                script.allow_drops = *allowed;
                true
            }
            Step::WorldLook { delta, duration } => {
                let Some(gesture) = &mut script.world_gesture else {
                    script.stop(&mut keys, &mut mouse, "world look lost its input ownership");
                    return;
                };
                if let Ok(camera) = cameras.single() {
                    debug!(
                        elapsed_ms = elapsed.as_millis(),
                        attached_camera_mode = camera.view_name(),
                        camera_pitch = camera.view_pitch(),
                        camera_yaw = camera.yaw,
                        "Script held world look trace"
                    );
                }
                gesture.sample(*delta, *duration, elapsed)
            }
            Step::DeleteCharacter { .. } => {
                let result = script
                    .deleting
                    .as_ref()
                    .ok_or_else(|| "Character deletion lost its request identity".to_owned())
                    .and_then(|request| online.deletion.observed(request));
                let result = result.and_then(|done| {
                    if !done && elapsed > MAX_ONLINE_WAIT { Err("Character deletion observation timed out; outcome is unconfirmed. Reconnect to inspect the list.".into()) }
                    else { Ok(done) }
                });
                match result {
                    Ok(false) => false,
                    Ok(true) => {
                        info!(character_deletion = %online.deletion.report(), "Character deletion observation");
                        true
                    }
                    Err(reason) => {
                        info!(character_deletion = %online.deletion.report(), "Character deletion observation");
                        script.stop(&mut keys, &mut mouse, &reason);
                        return;
                    }
                }
            }
            Step::Create(character) | Step::CreateRefused(character) => {
                let refusal_expected = matches!(step, Step::CreateRefused(_));
                match answered(
                    online.world(),
                    script.created_before,
                    &character.name,
                    refusal_expected,
                ) {
                    Ok(done) => done,
                    Err(reason) => {
                        script.stop(&mut keys, &mut mouse, &reason);
                        return;
                    }
                }
            }
            Step::WaitRelocation(limit) => {
                let world = online.world();
                let fresh = world
                    .last_same_zone_relocation()
                    .filter(|(revision, relocation)| {
                        world.in_world()
                            && Some((relocation.session_id, *revision)) != script.relocation_seen
                    });
                if let Some((revision, relocation)) = fresh {
                    script.relocation_seen = Some((relocation.session_id, revision));
                    info!(revision, position = ?relocation.position, "Script received same-zone relocation");
                    true
                } else if elapsed >= *limit {
                    script.stop(&mut keys, &mut mouse, "No same-zone relocation received");
                    return;
                } else {
                    false
                }
            }
            Step::WaitDead(limit) => {
                match fallen(online.world(), script.awaited, elapsed, *limit) {
                    Ok(done) => done,
                    Err(reason) => {
                        script.stop(&mut keys, &mut mouse, reason);
                        return;
                    }
                }
            }
            Step::Approach(range, duration) => {
                let distance = guide_target(script, &online, &players);
                distance.is_none_or(|distance| distance <= *range) || elapsed >= *duration
            }
            // Backs away facing the target until it is the range away; a
            // target gone ends the step as an approach's does.
            Step::KeepAway(range, duration) => {
                let distance = guide_target(script, &online, &players);
                distance.is_none_or(|distance| distance >= *range) || elapsed >= *duration
            }
            // Waits until `seen_text` of it would be true; the mark stays,
            // so the script can ask which ended the wait.
            Step::WaitText(text, limit) => {
                sight::seen_since(&chat, script.text_mark.unwrap_or_default(), text)
                    || elapsed >= *limit
            }
            Step::Chase(range, limit) => match chase(
                online.world(),
                script.awaited,
                &mut script.chase_seen,
                elapsed,
                *limit,
            ) {
                Ok(Chase::Caught) => true,
                Ok(Chase::OutOfTime) => {
                    info!("Script chase ended without a kill");
                    true
                }
                Ok(Chase::Aim(aim)) => {
                    let body = bodies.single().ok().copied();
                    let ground = collision
                        .as_ref()
                        .and_then(|collision| collision.0.as_ref());
                    let (Some(body), Some(ground)) = (body, ground) else {
                        script.stop(
                            &mut keys,
                            &mut mouse,
                            "chase needs current collision and body",
                        );
                        return;
                    };
                    let toward = match chase_route::aim(
                        script,
                        &online,
                        client,
                        body,
                        ground,
                        observed.7.as_deref(),
                        observed.4.vertical.airborne.as_ref(),
                        aim,
                        *range,
                        now,
                    ) {
                        Ok(toward) => toward,
                        Err(reason) => {
                            script.stop(&mut keys, &mut mouse, &reason);
                            return;
                        }
                    };
                    let running = toward
                        .is_some_and(|toward| runs(guide_toward(script, toward, &players), 0.0));
                    if running && script.acts.is_empty() {
                        script.acts = vec![Act::Forward];
                    } else if !running && script.holding() {
                        let guidance = script.guidance;
                        script.release_step(&mut keys, &mut mouse);
                        script.guidance = guidance;
                    }
                    false
                }
                Err(reason) => {
                    script.stop(&mut keys, &mut mouse, reason);
                    return;
                }
            },
            Step::ApproachObject {
                range, duration, ..
            } => {
                let Some(distance) = guide_object(script, &online, &players) else {
                    script.stop(&mut keys, &mut mouse, "approach object lost its object");
                    return;
                };
                if distance > *range && elapsed >= *duration {
                    // A later step such as `press f` would act on nothing.
                    script.stop(&mut keys, &mut mouse, "approach object ran out of time");
                    return;
                }
                distance <= *range
            }
            Step::Walk(_, duration)
            | Step::WalkObject { duration, .. }
            | Step::WalkPlace { duration, .. } => {
                use eq_client_core::movement::RouteStep;
                // An object walk ends only within its range; a plain walk also
                // ends at the end of a partial route or out of time.
                let object_range = match &step {
                    Step::WalkObject { range, .. } => Some(*range),
                    _ => None,
                };
                let place_range = match &step {
                    Step::WalkPlace { range, .. } => Some(*range),
                    _ => None,
                };
                // Validate admission even while detached. Geometry may wait,
                // but the detached interval is not route steering time.
                let ready = match walking::scene_ready(script, &online) {
                    Ok(ready) => ready,
                    Err(reason) => {
                        script.stop(&mut keys, &mut mouse, &reason);
                        return;
                    }
                };
                if detached_camera.iter().any(|free| free) {
                    script.walk_camera_pause.get_or_insert(now);
                    script.release_step(&mut keys, &mut mouse);
                    if let Some(route) = &mut script.route {
                        route.pause_steering(now);
                    }
                    return;
                }
                let paused = script
                    .walk_camera_pause
                    .take()
                    .map(|since| now.saturating_sub(since));
                if let Some(paused) = paused {
                    if let Some((_, since)) = &mut script.current {
                        *since += paused;
                    }
                    // Rebuild even when the render clock did not advance: the
                    // server may have moved the player during the detachment.
                    script.route = None;
                    script.following = None;
                    script.search_frames = None;
                    script.door_wait = None;
                }
                let elapsed = elapsed.saturating_sub(paused.unwrap_or(Duration::ZERO));
                if !ready {
                    script.release_step(&mut keys, &mut mouse);
                    if elapsed >= *duration {
                        script.stop(
                            &mut keys,
                            &mut mouse,
                            "walk ran out of time waiting for current-zone geometry",
                        );
                    }
                    return;
                }
                let body = bodies.single().ok().copied();
                let world = collision
                    .as_ref()
                    .and_then(|collision| collision.0.as_ref());
                let (Some(world), Some(body)) = (world, body) else {
                    script.stop(&mut keys, &mut mouse, "walk lost its goal or collision");
                    return;
                };
                let range = match &step {
                    Step::Walk(range, _)
                    | Step::WalkObject { range, .. }
                    | Step::WalkPlace { range, .. } => *range,
                    _ => unreachable!(),
                };
                match walking::prepare(
                    script,
                    &step,
                    &online,
                    client,
                    body,
                    world,
                    observed.7.as_deref(),
                    observed.4.vertical.airborne.is_some(),
                    range,
                ) {
                    Ok(true) => (),
                    Ok(false) => {
                        script.release_step(&mut keys, &mut mouse);
                        if elapsed >= *duration {
                            script.stop(&mut keys,&mut mouse,"walk ran out of time waiting for its destination or current-zone mesh");
                        }
                        return;
                    }
                    Err(reason) => {
                        script.stop(&mut keys, &mut mouse, &reason);
                        return;
                    }
                }
                let Some((feet, goal)) = walk_ends(
                    &online,
                    client,
                    body,
                    script.approached,
                    script.place.as_ref(),
                    Some(world),
                    None,
                ) else {
                    script.stop(
                        &mut keys,
                        &mut mouse,
                        "walk lost its current-zone destination",
                    );
                    return;
                };
                let posture = online
                    .world()
                    .player()
                    .and_then(|player| online.world().posture(player.spawn_id));
                let height =
                    crate::posture::movement_height(client, online.world(), &body, posture);
                let headroom_refused =
                    observed.4.vertical.headroom_refused
                        && observed.4.sample.last_sent.is_some_and(|sent| {
                            real.now().saturating_duration_since(sent) <= elapsed
                        });
                if headroom_refused && !observed.4.vertical.headroom_retry {
                    script.stop(&mut keys, &mut mouse, HEADROOM_REFUSED);
                    return;
                }
                if headroom_refused && posture != Some(eq_client_core::PostureState::Ducking) {
                    if let Some(route) = script.route.as_mut() {
                        route.pause_steering(now);
                    }
                    // Keep the ordinary timeout while waiting for the same
                    // admission's automatic Duck. Input owns that request.
                    if elapsed >= *duration {
                        script.stop(
                            &mut keys,
                            &mut mouse,
                            "walk ran out of time waiting for automatic duck",
                        );
                    }
                    return;
                }
                let (waited, slowest_frame) = if script
                    .route
                    .as_ref()
                    .is_some_and(eq_client_core::movement::Route::is_searching)
                {
                    let frames = script.search_frames.get_or_insert(SearchFrames {
                        began: now,
                        last: now,
                        slowest: Duration::ZERO,
                        count: 0,
                    });
                    frames.slowest = frames.slowest.max(now.saturating_sub(frames.last));
                    frames.last = now;
                    frames.count += 1;
                    (
                        now.saturating_sub(frames.began).as_secs_f32(),
                        frames.slowest.as_secs_f32() * 1000.0,
                    )
                } else {
                    script.search_frames = None;
                    (0.0, 0.0)
                };
                let Some(route) = script.route.as_mut() else {
                    script.stop(&mut keys, &mut mouse, "walk lost its route");
                    return;
                };
                if script.door_wait.is_none() {
                    route.refresh_passages(world, feet, goal, |id| route_door(&online, id));
                }
                let searching = route.is_searching();
                route.movement_height(height, feet, goal);
                let call = std::time::Instant::now();
                // Off the ground, the fall brings the walker to its waypoint.
                let falling = observed
                    .4
                    .vertical
                    .airborne
                    .as_ref()
                    .is_some_and(|airborne| airborne.peak().is_some());
                // A fresh player position can reach the destination while an older path is still in flight.
                let step = if !falling
                    && place_range.is_some_and(|range| {
                        walking::end(feet, goal, range, false, false) == Ok(true)
                    }) {
                    RouteStep::Arrived
                } else {
                    route.next_with(world, (feet, falling), goal, SEARCH_BUDGET, now)
                };
                let call = call.elapsed();
                if let RouteStep::Toward(toward) = step {
                    if !falling
                        && script.following.is_none_or(|last| last.toward != toward)
                        && let Err(reason) = drops::leg(
                            &world.clone().with_collision_height(height),
                            online.world(),
                            client,
                            body,
                            feet,
                            toward,
                            script.allow_drops,
                        )
                    {
                        script.stop(&mut keys, &mut mouse, reason);
                        return;
                    }
                    let traced = script.following.and_then(|following| following.traced);
                    let mut following = Following {
                        toward,
                        index: route.waypoints_reached(),
                        ahead: route.remaining(),
                        left: route.distance_left(feet, goal),
                        traced,
                    };
                    if traced.is_none_or(|traced| now.saturating_sub(traced) >= TRACE_EVERY) {
                        following.traced = Some(now);
                        debug!(
                            feet = ?eq_point(feet),
                            toward = ?eq_point(toward),
                            goal = ?eq_point(goal),
                            mesh_generation = ?observed.7.as_deref().map(crate::zone_navmesh::ZoneNavMesh::generation),
                            profile = ?observed.7.as_deref().map(|meshes| meshes.walker_size(body, client)),
                            polygons = ?observed.7.as_deref().and_then(|meshes| {
                                meshes.for_zone_walker(online.world().zone(), meshes.walker_size(body, client)).ok()
                            }).map(|mesh| (mesh.locate(feet), mesh.locate(toward), mesh.locate(goal))),
                            index = following.index,
                            ahead = following.ahead,
                            left = following.left,
                            "Script walk following"
                        );
                    }
                    script.following = Some(following);
                    log_quiet(&mut script.quiet, &observed.4, real.now());
                } else {
                    script.quiet = None;
                }
                if call >= SLOW_ROUTE_CALL {
                    let phase = match (searching, route.is_searching()) {
                        (true, false) => "result",
                        (true, true) => "searching",
                        (false, true) => "search again",
                        (false, false) => "following",
                    };
                    let ms = call.as_secs_f32() * 1000.0;
                    info!(ms, phase, "Script route call slow");
                }
                if searching
                    && !route.is_searching()
                    && let Some(found) = route.detoured()
                {
                    let (expanded, _) = route.searched().unwrap_or_default();
                    let waypoints = route.remaining();
                    let timing = route.search_timing().unwrap_or_default();
                    info!(
                        queued = timing.queued.as_secs_f32(),
                        ran = timing.ran.as_secs_f32(),
                        found,
                        expanded,
                        waypoints,
                        waited,
                        slowest_frame,
                        "Script walk detour ready"
                    );
                } else if searching && !route.is_searching() {
                    let (waypoints, partial) = (route.remaining(), route.partial());
                    let (expanded, open) = route.searched().unwrap_or_default();
                    let (height, drops) = (route.height(), observed.4.vertical.airborne.is_some());
                    let reach = route.reach();
                    let timing = route.search_timing().unwrap_or_default();
                    let planned = Planned::of(route.planned());
                    info!(
                        allow_damaging_drops = script.allow_drops,
                        waypoints,
                        waited,
                        queued = timing.queued.as_secs_f32(),
                        ran = timing.ran.as_secs_f32(),
                        obstacles = timing.obstacles,
                        snapshot_ms = timing.snapshot.as_secs_f32() * 1000.0,
                        handoff_ms = timing.handoff.as_secs_f32() * 1000.0,
                        slowest_frame,
                        partial,
                        reach,
                        expanded,
                        open,
                        ?feet,
                        ?goal,
                        height,
                        drops,
                        planner = planned.planner,
                        legs = planned.legs,
                        clear = planned.clear,
                        drops = planned.drops,
                        repaired = planned.repaired,
                        fallback = planned.fallback,
                        "Script route ready"
                    );
                    if let Some(eq_client_core::movement::Planned::Mesh {
                        fallback: Some(why),
                        ..
                    }) = route.planned()
                    {
                        warn!(?why, ?feet, ?goal, "Script route fell back to the grid");
                        script
                            .progress
                            .event(format!("Walk fell back to grid search: {why:?}"));
                    }
                    if partial && let Some(end) = route.end() {
                        log_partial_route(&online, end);
                    }
                } else if !searching && route.is_searching() {
                    log_stall(
                        true,
                        (feet, height),
                        script.following,
                        &observed.4,
                        world,
                        real.now(),
                    );
                }
                let distance = Vec2::new(goal.x - feet.x, goal.z - feet.z).length();
                // Where an object walk ends, so a partial route shows in the log.
                let log_end = |online: &super::online::OnlineState| {
                    if object_range.is_some()
                        && let Some(player) = online.world().player()
                    {
                        let at = player.position;
                        info!(
                            x = at.x,
                            y = at.y,
                            z = at.z,
                            distance,
                            "Script walk object ended"
                        );
                    }
                };
                let (arrived, out_of_time) = match step {
                    RouteStep::Unreachable => {
                        log_end(&online);
                        script.stop(&mut keys, &mut mouse, "no walkable path from here");
                        return;
                    }
                    RouteStep::Stalled => {
                        let refused = observed.4.sample.refused.as_deref();
                        log_stall(
                            false,
                            (feet, height),
                            script.following,
                            &observed.4,
                            world,
                            real.now(),
                        );
                        let reason = refused.map_or_else(
                            || "walk made no progress, even after searching again".to_owned(),
                            |refused| {
                                format!("walk made no progress; last step refused: {refused}")
                            },
                        );
                        log_end(&online);
                        script.stop(&mut keys, &mut mouse, &reason);
                        return;
                    }
                    RouteStep::Arrived => (true, false),
                    RouteStep::OpenDoor(id) => {
                        // Stand at the door: click it as the use key would, then wait.
                        script.release_step(&mut keys, &mut mouse);
                        let door = online.world().doors().entries().get(&id);
                        let within_use =
                            door.zip(online.world().player())
                                .is_some_and(|(door, player)| {
                                    let at =
                                        |p| Vec3::from_array(eq_client_core::render_position(p));
                                    at(door.position).distance(at(player.position))
                                        <= eq_client_core::doors::Doors::USE_DISTANCE
                                });
                        let mut wait = script
                            .door_wait
                            .filter(|wait| wait.id == id)
                            .unwrap_or(DoorWait::new(id));
                        let open = door.and_then(eq_client_core::doors::Door::active_endpoint);
                        let hinge = observed
                            .6
                            .as_ref()
                            .and_then(|hinges| hinges.0.get(&id).copied());
                        match wait.act(open, hinge, within_use, now) {
                            DoorAction::Click => {
                                if let Some(door) = door {
                                    info!(
                                        id,
                                        model = %door.model,
                                        open_type = door.open_type,
                                        x = door.position.x,
                                        y = door.position.y,
                                        z = door.position.z,
                                        "Script walk opening door"
                                    );
                                }
                                super::doors::open(id, &online, &observed.1);
                                script.door_wait = Some(wait);
                            }
                            DoorAction::Wait => script.door_wait = Some(wait),
                            DoorAction::Reroute => {
                                info!(id, ?hinge, "Script walk door open; searching around it");
                                script.door_wait = Some(wait);
                                if let Some(route) = script.route.as_mut() {
                                    route.reroute(world, feet, goal, id);
                                }
                            }
                            DoorAction::Refuse(reason) => {
                                info!(id, reason, "Script walk door did not open");
                                script.door_wait = None;
                                if let Some(route) = script.route.as_mut() {
                                    route.refused(id, feet, goal);
                                }
                            }
                        }
                        (false, elapsed >= *duration)
                    }
                    RouteStep::Searching => {
                        // Stand still while a stalled route searches again.
                        script.release_step(&mut keys, &mut mouse);
                        (false, elapsed >= *duration)
                    }
                    RouteStep::Toward(next) => {
                        if let Some(DoorWait {
                            id,
                            asked: Some(asked),
                            ..
                        }) = script.door_wait.take()
                        {
                            let waited = now.saturating_sub(asked).as_secs_f32();
                            info!(id, waited, "Script walk door opened");
                        }
                        let to = next - feet;
                        script.guidance = Some(eq_client_core::world_heading(to.x.atan2(to.z)));
                        let advance = falling
                            || online.world().player().is_some_and(|player| {
                                route.can_advance_facing(
                                    &crate::scene_collision::player_view(
                                        world,
                                        bare_terrain.as_deref(),
                                        observed.9.as_deref(),
                                        &online,
                                    ),
                                    feet,
                                    next,
                                    eq_client_core::render_heading(player.position.heading),
                                )
                            });
                        if advance && script.acts.is_empty() {
                            script.acts.push(Act::Forward);
                        } else if !advance {
                            script.acts.retain(|act| *act != Act::Forward);
                        }
                        (false, elapsed >= *duration)
                    }
                };
                let ended = if let Some(range) = place_range {
                    Some(walking::end(feet, goal, range, arrived, out_of_time))
                } else {
                    object_range.map(|range| object_walk_end(distance, range, arrived, out_of_time))
                };
                match ended {
                    None => arrived || out_of_time,
                    Some(Ok(done)) => {
                        if done {
                            log_end(&online);
                        }
                        done
                    }
                    Some(Err(reason)) => {
                        log_end(&online);
                        script.stop(&mut keys, &mut mouse, &reason);
                        return;
                    }
                }
            }
            Step::FaceHeading(heading) => {
                let at = online
                    .world()
                    .player()
                    .map(|player| player.position.heading);
                // The shortest turn between the two, in heading units.
                if at.is_some_and(|at| {
                    ((at - heading + 256.0).rem_euclid(512.0) - 256.0).abs() <= FACED
                }) {
                    true
                } else if elapsed >= FACE_LIMIT {
                    script.stop(&mut keys, &mut mouse, "face did not reach its heading");
                    return;
                } else {
                    false
                }
            }
            // Held movement keys are traced too, to measure motion cadence.
            Step::Hold(_, duration) | Step::Move(_, duration) | Step::Trace(duration) => {
                if let Ok(transform) = players.single() {
                    let (x, y, z, heading) = report::placement(transform);
                    debug!(
                        dt_ms = time.delta_secs() * 1000.0,
                        x, y, z, heading, "Script trace"
                    );
                }
                elapsed >= *duration
            }
            Step::WaitServers | Step::WaitSelect | Step::WaitOnline | Step::WaitZone(_) => {
                if elapsed > MAX_ONLINE_WAIT {
                    script.stop(&mut keys, &mut mouse, "server state did not arrive");
                    return;
                }
                if matches!(step, Step::WaitServers) {
                    front.screen(&online) == super::login::Screen::Servers
                        && online
                            .world()
                            .servers()
                            .is_some_and(|list| list.asked.is_none())
                } else {
                    let covered = observed.5.as_ref().is_some_and(|loading| loading.covered());
                    arrived(&step, &online, covered)
                }
            }
            Step::Click(target) | Step::RightClick(target) | Step::ClickWith { target, .. } => {
                if elapsed > MAX_WAIT {
                    script.stop(&mut keys, &mut mouse, "the pointer stayed over the window");
                    return;
                }
                if !script.background_owns_input()
                    && window.is_some_and(|window| window.cursor_position().is_some())
                {
                    script.progress.phase = Phase::WaitingForPointer;
                    return;
                }
                if let Some(thing) = scene_thing(*target, online.world()) {
                    // A thing in the scene, clicked where it shows
                    // (checklist 6.587); the next frames go through
                    // `scene_frame`.
                    match thing {
                        Ok(thing) => {
                            if let Some(scene) = scene.as_deref_mut() {
                                *scene = crate::target::ScenePointer::default();
                            }
                            script.scene = Some(SceneClick::new(thing));
                            script.current = Some((step.clone(), now));
                        }
                        Err(reason) => script.stop(&mut keys, &mut mouse, reason),
                    }
                    return;
                }
                let entity = match aim_click(
                    script,
                    (*target, now),
                    (&mut aim, &mut commands),
                    (&mut buttons, &layout, &needs),
                    online.world(),
                ) {
                    Ok(Some(entity)) => entity,
                    Ok(None) => return,
                    Err(reason) => {
                        script.stop(&mut keys, &mut mouse, &reason);
                        return;
                    }
                };
                press(&mut commands, entity, *target, &mut buttons, &mut pointers);
                let button = if matches!(
                    step,
                    Step::RightClick(_) | Step::ClickWith { right: true, .. }
                ) {
                    MouseButton::Right
                } else {
                    MouseButton::Left
                };
                if let Step::ClickWith {
                    keys: modifiers, ..
                } = &step
                {
                    // Down with the button, so the press reads them.
                    for key in modifiers {
                        keys.press(*key);
                    }
                    script.held.clone_from(modifiers);
                }
                keys.mark_pointer(button, Some(entity), true);
                mouse.press(button);
                script.clicked = Some(button);
                script.pressed = Some(entity);
                return;
            }
            Step::HoldClick(target, duration) => {
                if script.clicked.is_none() {
                    // Pressed as a click presses, the hold is timed from the
                    // press.
                    if elapsed > MAX_WAIT {
                        script.stop(&mut keys, &mut mouse, "the pointer stayed over the window");
                        return;
                    }
                    if !script.background_owns_input()
                        && window.is_some_and(|window| window.cursor_position().is_some())
                    {
                        script.progress.phase = Phase::WaitingForPointer;
                        return;
                    }
                    let entity = match aim_click(
                        script,
                        (*target, now),
                        (&mut aim, &mut commands),
                        (&mut buttons, &layout, &needs),
                        online.world(),
                    ) {
                        Ok(Some(entity)) => entity,
                        Ok(None) => return,
                        Err(reason) => {
                            script.stop(&mut keys, &mut mouse, &reason);
                            return;
                        }
                    };
                    press(&mut commands, entity, *target, &mut buttons, &mut pointers);
                    keys.mark_pointer(MouseButton::Left, Some(entity), true);
                    mouse.press(MouseButton::Left);
                    script.clicked = Some(MouseButton::Left);
                    script.pressed = Some(entity);
                    script.current = Some((step.clone(), now));
                    return;
                }
                if elapsed < *duration {
                    return;
                }
                // Let go over the control it pressed, as a click lets go.
                if let Some(entity) = script.pressed
                    && let Ok((_, mut interaction, ..)) = buttons.get_mut(entity)
                {
                    interaction.set_if_neq(Interaction::Hovered);
                }
                true
            }
            Step::Hover(target) => {
                // The real pointer coming back over the window ends the glide
                // where it is, and the hover rests on the control as it would
                // without one; a glide that ends over another control stops
                // the script, as a click's does.
                let target_entity = script
                    .glide
                    .filter(|_| script.scrolling.is_none())
                    .map(|glide| glide.target)
                    .or_else(|| find(*target, &buttons, &layout));
                let inside = !script.background_owns_input()
                    && window.is_some_and(|window| window.cursor_position().is_some());
                if let Some(entity) = target_entity.filter(|_| !inside) {
                    match scroll_to(
                        script,
                        (entity, now),
                        (&mut aim, &mut commands),
                        &mut buttons,
                    ) {
                        Ok(true) => (),
                        Ok(false) => return,
                        Err(reason) => {
                            script.stop(&mut keys, &mut mouse, &reason);
                            return;
                        }
                    }
                }
                let ended_over = match target_entity {
                    Some(entity) if !inside => match glide(
                        script,
                        (entity, now),
                        (&mut aim, &mut commands),
                        &mut buttons,
                    ) {
                        Glided::Moving => return,
                        Glided::Over(over) => Some(over),
                    },
                    _ => None,
                };
                script.glide = None;
                script.scrolling = None;
                let Some(entity) = find(*target, &buttons, &layout) else {
                    script.stop(&mut keys, &mut mouse, "hover target is not visible");
                    return;
                };
                if ended_over.is_some_and(|over| over != Some(entity)) {
                    script.stop(&mut keys, &mut mouse, "the hover target is covered");
                    return;
                }
                point(script, Some(entity), &mut commands, &mut buttons);
                script.hovering = Some(entity);
                true
            }
            _ => true,
        };
        if !done {
            return;
        }
        script.release_step(&mut keys, &mut mouse);
        script.current = None;
        if native_busy {
            script.owns_input = false;
        }
        script.route = None;
        script.walk_scope = None;
        script.walk_generation = None;
        script.walk_waiting = None;
        script.walk_camera_pause = None;
        script.place = None;
        script.place_lookup = None;
        script.glide = None;
        script.scrolling = None;
        script.following = None;
        script.quiet = None;
        script.awaited = None;
        script.approached = None;
        script.deleting = None;
        if let Some(crossing) = &mut script.crossing {
            crossing.waiting = true;
            return;
        }
        if entry_target(&step).is_some() {
            // A held menu entry also closes the menu after this release.
            return;
        }
    }
    script.progress.complete_step();
    let single_step = matches!(script.mode, RunMode::OneStep);
    if script.mode != RunMode::PauseRequested
        && script.steps.is_empty()
        && script.language.as_ref().is_some_and(|run| run.paced(now))
    {
        return;
    }
    let skipped_breakpoint = script.debug.skip;
    if !script.advance(now) || script.breakpoint(now) {
        if matches!(script.mode, RunMode::Paused(_)) {
            script.release(&mut keys, &mut mouse);
        }
        return;
    }
    let sight = sight::Sight {
        motion: Some(&observed.4),
        world: online.world(),
        spells: observed.8.as_deref(),
        clock: client.clock(),
        now: real.now(),
        chat: Some(&chat),
        text_mark: script.text_mark.unwrap_or_default(),
        filters: observed
            .9
            .as_deref()
            .map(|options| &options.options.chat_filters),
        shown: Some(&shown),
    };
    if let Err(reason) = script.queue_statement(&sight, now) {
        script.stop(&mut keys, &mut mouse, &reason);
        script.retire(&mut commands);
        return;
    }
    let Some(QueuedStep { step, line }) = script.steps.pop_front() else {
        return;
    };
    // A walk may have just completed while native UI input was active. Do not
    // hand that movement exemption to a subsequent click or authored key step.
    if native_busy && !walking::is_step(&step) && !input::independent(&step) {
        script.steps.push_front(QueuedStep { step, line });
        // The interpreter materialized this action after the debugger check,
        // but it has not executed the line or used a single-step request yet.
        script.debug.skip = skipped_breakpoint;
        if single_step {
            script.mode = RunMode::OneStep;
        }
        script.owns_input = false;
        script.progress.phase = Phase::WaitingForInput;
        return;
    }
    // A window the EQ menu doesn't list ends the script before the menu is
    // opened, so a failed entry never leaves the menu open behind it.
    if !menu.open
        && let Some(ClickTarget::Toggle(key)) = entry_target(&step)
        && let Some(id) = super::windows::WindowId::named(key)
        && !super::windows::menu::lists(
            id,
            front.screen(&online) == super::login::Screen::World,
            &shown,
        )
    {
        let reason = format!("the EQ menu does not list the {key} window");
        script.stop(&mut keys, &mut mouse, &reason);
        return;
    }
    // An entry of the closed EQ menu: the script opens the menu with its own
    // button first, as a player would, then comes back to the entry.
    let (step, authored) = match opens_menu_first(&step, menu.open, script.menu_opening, now) {
        Ok(MenuWait::OpenFirst) => {
            script.menu_opening = entry_target(&step).map(MenuOpening::Clicking);
            script.steps.push_front(QueuedStep { step, line });
            (
                Step::Click(ClickTarget::Button("selector", "EQButton")),
                false,
            )
        }
        Ok(MenuWait::Opening) => {
            // The menu opens a frame or more after the button's release.
            script.steps.push_front(QueuedStep { step, line });
            return;
        }
        Ok(MenuWait::Go) => {
            script.menu_opening = None;
            (step, true)
        }
        Err(reason) => {
            script.stop(&mut keys, &mut mouse, &reason);
            return;
        }
    };
    if authored || script.progress.flow.is_none() {
        script.progress.begin(line);
    } else {
        script.progress.line = line;
    }
    screenshot::log_step(&step);
    let step = if let Step::CrossZone {
        zone,
        exit,
        timeout,
    } = &step
    {
        match safeguards::Crossing::start(&online, zone, now + *timeout, exit.is_none()) {
            Err(reason) => {
                script.stop(&mut keys, &mut mouse, reason);
                return;
            }
            Ok(crossing) => {
                script.cancel_press(&mut buttons, &mut commands);
                script.release(&mut keys, &mut mouse);
                script.clear_world_step();
                script.progress.expected_world = Some(crossing.source.clone());
                script.crossing = Some(crossing);
                let Some((reference, range)) = exit else {
                    return;
                };
                Step::WalkPlace {
                    destination: PlaceDestination::ExitReference(*reference),
                    range: *range,
                    duration: *timeout,
                }
            }
        }
    } else {
        step
    };
    match &step {
        Step::CrossZone { .. } => unreachable!("cross_zone was expanded above"),
        Step::AbortIf(guard) => {
            if let Err(reason) = script.guards.arm(*guard, &online, real.now()) {
                script.stop(&mut keys, &mut mouse, reason);
            }
            return;
        }
        Step::RunbookMark(id, item) => {
            if let Err(reason) = bridge
                .as_mut()
                .ok_or("no active Runbook")
                .and_then(|bridge| bridge.mark(*id, item, &online))
            {
                script.stop(&mut keys, &mut mouse, reason);
            }
            return;
        }
        Step::DeleteCharacter { name, confirmation } => {
            match online.script_character_deletion(name, confirmation, &observed.1) {
                Ok(request) => {
                    script.deleting = Some(request);
                    info!(character_deletion = %online.deletion.report(), "Character deletion observation");
                }
                Err(reason) => {
                    script.stop(&mut keys, &mut mouse, &reason);
                    return;
                }
            }
        }
        Step::Create(character) | Step::CreateRefused(character) => {
            if online.deletion.blocked() {
                script.stop(
                    &mut keys,
                    &mut mouse,
                    "Character deletion is awaiting attention; Back / Disconnect is available",
                );
                return;
            }
            let sent = online.selection.as_ref().is_some_and(|selection| {
                let mut character = character.clone();
                if let Some(rules) = selection.can_create() {
                    character.start_zone =
                        start_zone_for(rules, &character, online.world().pvp_rule());
                }
                observed
                    .1
                    .send(
                        online.world(),
                        eq_client_core::ClientCommand::CreateCharacter {
                            selection_id: selection.id(),
                            character,
                        },
                    )
                    .is_ok()
            });
            if !sent {
                script.stop(
                    &mut keys,
                    &mut mouse,
                    "character creation could not be sent",
                );
                return;
            }
            // The step waits for the world's answer to this request.
            script.created_before = online.world().creation().map(|last| last.count);
        }
        Step::Slash(_) | Step::Gm(_) | Step::Chat(_) | Step::AlternateAdvancement(_)
            if !online.in_world() =>
        {
            // The worker discards commands while zoning, dead or disconnected.
            script.stop(
                &mut keys,
                &mut mouse,
                concat!(
                    "slash, gm, chat and AA steps need a character in the world; ",
                    "wait_online or wait_zone first"
                ),
            );
            return;
        }
        Step::Drag(window, to) => {
            if let Some(id) = super::windows::WindowId::named(window) {
                moves.0.push((id, *to));
            }
            return;
        }
        Step::Slash(command) => {
            // A social, however it is spelled, keeps the named step's ownership.
            let spelled = crate::commands::spelled(command);
            if spelled
                .as_deref()
                .is_some_and(|line| super::socials::Request::parse(line).is_some())
            {
                script.stop(
                    &mut keys,
                    &mut mouse,
                    "Use a named social step in a script.",
                );
                return;
            }
            let qol = observed
                .9
                .as_ref()
                .map_or_else(Default::default, |options| options.options.qol);
            // The line runs exactly as a typed one, stamped with the script's
            // admission: the same rules, paces, camp and departures.
            let outbox = observed.1.for_script(script.chat_admission());
            if let Err(error) =
                super::chat::submit_typed_line(command, &mut chat, &mut online, &outbox, &qol)
            {
                script.stop(&mut keys, &mut mouse, &error);
            } else if outbox.sent_chat() {
                // A typed chat word (`say`, `ooc` and the rest) meets the
                // session's pace, so a refusal after it fails this step.
                script.chatted = Some((real.now(), script.progress.line()));
            }
            return;
        }
        Step::Social(command) => {
            if !online.in_world() {
                script.stop(
                    &mut keys,
                    &mut mouse,
                    "social script steps need a character in the world",
                );
                return;
            }
            let request = super::socials::Request::parse(command)
                .unwrap_or_else(|| Err("expected a social control request".into()))
                .and_then(|request| {
                    chat.queue_social(request, Some(script.progress.identity.clone()))
                });
            match request {
                Ok(()) => {
                    script.stepped_social = single_step;
                    script.chatted = Some((real.now(), script.progress.line()));
                }
                Err(error) => script.stop(&mut keys, &mut mouse, &error),
            }
            return;
        }
        Step::Give => {
            let world = online.world();
            let Some(target) = world.target().selected else {
                script.stop(&mut keys, &mut mouse, "give needs a target");
                return;
            };
            if world.target_stale() {
                script.stop(&mut keys, &mut mouse, "give target is no longer available");
            } else if let Err(failure) = super::give::offer(target, &mut online, &observed.1) {
                script.stop(&mut keys, &mut mouse, failure.text());
            }
            return;
        }
        Step::Interact {
            admission,
            spawn,
            revision,
        } => {
            // A boat goes to the piloting request, as a right-click does,
            // under this script's world (read R35).
            let world = online.world();
            if world.in_world()
                && world.session_id() == Some(*admission)
                && world.target().selected == Some(*spawn)
                && !world.target_stale()
                && world
                    .spawn(*spawn)
                    .is_some_and(|known| known.revision == *revision)
                && super::trade::spawn_use::boat(world, *spawn)
            {
                let scope = observed.1.script_world(world);
                chat.interact_with_boat(*spawn, scope);
                return;
            }
            if let Err(reason) = observed.2.script_interact(
                &mut online,
                &observed.1,
                &mut shown,
                client,
                (*admission, *spawn, *revision),
            ) {
                script.stop(&mut keys, &mut mouse, reason);
            }
            return;
        }
        Step::RespondToPopup {
            admission,
            serial,
            action,
        } => {
            if let Err(reason) = super::dialogs::respond(
                online.world(),
                &observed.1,
                *admission,
                *serial,
                *action,
                real.now(),
            ) {
                script.stop(&mut keys, &mut mouse, reason);
            }
            return;
        }
        Step::AnswerSacrifice {
            admission,
            sequence,
            accept,
        } => {
            let id = eq_client_core::confirmations::ConsentId {
                session_id: *admission,
                kind: eq_client_core::confirmations::ConsentKind::Sacrifice,
                sequence: *sequence,
            };
            match super::sacrifice::answer_script(
                &mut online,
                &observed.1,
                (id, *accept),
                script.chat_admission(),
                client,
                messages.as_deref(),
            ) {
                Ok(Some(line)) => chat.history.push(line),
                Ok(None) => (),
                Err(reason) => script.stop(&mut keys, &mut mouse, reason),
            }
            return;
        }
        Step::InspectPlayer {
            admission,
            spawn,
            revision,
        } => {
            if let Err(reason) =
                super::dialogs::inspect(online.world(), &observed.1, *admission, *spawn, *revision)
            {
                script.stop(&mut keys, &mut mouse, reason);
            }
            return;
        }
        Step::RaidText {
            admission,
            member,
            text,
        } => {
            if let Err(reason) = super::raid::details::set(
                &online,
                &shown,
                *admission,
                member.as_deref(),
                text,
                &mut raid_editors,
            ) {
                script.stop(&mut keys, &mut mouse, reason);
            }
            return;
        }
        Step::InspectNote { admission, text } => {
            if let Err(reason) =
                super::dialogs::note::set(&online, &shown, *admission, text, &mut inspect_editors)
            {
                script.stop(&mut keys, &mut mouse, reason);
            }
            return;
        }
        Step::InspectLink {
            admission,
            message,
            ordinal,
        } => {
            let result = (|| {
                if !online.in_world() || online.world().session_id() != Some(*admission) {
                    return Err("Item inspection needs the current admission");
                }
                let (_, _, link) = chat
                    .script_links(*admission)
                    .find(|(id, index, _)| id == message && index == ordinal)
                    .ok_or("Item link is unknown or no longer available")?;
                item.inspect_link(link, &online, &observed.1, real.now())
            })();
            if let Err(reason) = result {
                script.stop(&mut keys, &mut mouse, reason);
            }
            return;
        }
        Step::ComposeLink {
            admission,
            message,
            ordinal,
        } => {
            if let Err(reason) = chat.compose_link((*admission, *message, *ordinal), &online) {
                script.stop(&mut keys, &mut mouse, reason);
            }
            return;
        }
        Step::ComposeOwnedLink { admission, slot } => {
            let world = online.world();
            if !online.in_world() || world.session_id() != Some(*admission) {
                script.stop(
                    &mut keys,
                    &mut mouse,
                    "Item link composition needs the current admission",
                );
            } else if let Err(reason) = chat.compose_owned_link(*slot, &online) {
                script.stop(&mut keys, &mut mouse, &reason);
            }
            return;
        }
        Step::AlternateAdvancement(request) => {
            // One command and done: the session decides, and its refusal is
            // said in chat; the step never waits on the server or retries.
            if let Err(error) = aa_request(*request, script.chat_admission(), &observed.1, &online)
            {
                script.stop(&mut keys, &mut mouse, &error);
            }
            return;
        }
        Step::Gm(_) | Step::Chat(_) => {
            let command = match &step {
                Step::Gm(command) => gm_request(command, script.local, online.world()),
                Step::Chat(chat) => Ok(eq_client_core::ClientCommand::SendChat(chat.clone())),
                _ => return,
            };
            // Whatever goes as chat meets the session's pace, a `#` command
            // among it, so a refusal after it fails this step (6.523).
            let chats = command.as_ref().is_ok_and(super::outbox::is_chat);
            let sent = command.and_then(|command| {
                observed
                    .1
                    .for_script(script.chat_admission())
                    .send(online.world(), command)
                    .map_err(|refusal| refusal.text().to_owned())
            });
            match sent {
                Err(error) => script.stop(&mut keys, &mut mouse, &error),
                Ok(()) if chats => {
                    script.chatted = Some((real.now(), script.progress.line()));
                }
                Ok(()) => (),
            }
            return;
        }
        Step::PressWindow(name) => {
            let window = super::windows::WindowId::named(name)
                .filter(|window| window.describe().toggle != super::windows::Toggle::Never);
            if let Some(window) = window.filter(|_| online.world().in_world()) {
                chat.toggled = Some(window);
            } else {
                script.stop(
                    &mut keys,
                    &mut mouse,
                    "that window shortcut needs a character in the world",
                );
                return;
            }
        }
        Step::Press(chord) | Step::Hold(chord, _) => {
            for key in chord {
                keys.press(*key);
            }
            script.held.clone_from(chord);
        }
        Step::KeyDown(chord) => {
            for key in chord {
                if !script.latched.contains(key) {
                    keys.press(*key);
                    script.latched.push(*key);
                }
            }
        }
        Step::KeyUp(chord) => {
            for key in chord {
                if let Some(index) = script.latched.iter().position(|held| held == key) {
                    script.latched.remove(index);
                    if !script.held.contains(key) {
                        keys.release(*key);
                    }
                }
            }
        }
        Step::Login => {
            if front.screen(&online) != super::login::Screen::Login || front.running() {
                script.stop(&mut keys, &mut mouse, "login needs the login screen");
            } else if let Err(reason) = front.type_scripted() {
                script.stop(&mut keys, &mut mouse, reason);
            } else {
                front.request = Some(super::login::Request::Connect);
            }
            return;
        }
        Step::Server(name) => {
            let listed = online.world().servers().and_then(|list| {
                list.servers
                    .iter()
                    .position(|server| server.name.eq_ignore_ascii_case(name))
                    .map(|index| (index, list.servers[index].status.open()))
            });
            match listed {
                Some((index, true)) => {
                    front.highlighted = Some(index);
                    front.request = Some(super::login::Request::Play);
                }
                Some((_, false)) => {
                    script.stop(&mut keys, &mut mouse, "world takes no players now");
                }
                None => script.stop(&mut keys, &mut mouse, "world is not listed"),
            }
            return;
        }
        Step::Select(name) => {
            if online.deletion.blocked() {
                script.stop(
                    &mut keys,
                    &mut mouse,
                    "Character deletion is awaiting attention; Back / Disconnect is available",
                );
                return;
            }
            if !online
                .selection
                .as_mut()
                .is_some_and(|selection| selection.choose_named(name))
            {
                script.stop(&mut keys, &mut mouse, "character is not listed");
                return;
            }
            keys.press(KeyCode::Enter);
            script.held = vec![KeyCode::Enter];
        }
        Step::Camera {
            heading,
            relative,
            pitch,
            radius,
        } => {
            let base = if *relative {
                players
                    .single()
                    .map_or(0.0, |transform| report::placement(transform).3)
            } else {
                0.0
            };
            for mut camera in &mut cameras {
                // The view holds the pitch and distance within its own
                // ranges from the next frame, as it holds the mouse's.
                camera.reset_view();
                camera.yaw = super::behind(eq_client_core::render_heading(base + *heading));
                camera.pitch = pitch.to_radians();
                if let Some(radius) = radius {
                    camera.radius = *radius;
                }
            }
            return;
        }
        Step::PreviewWheel(_) | Step::WorldWheel(_) | Step::WorldLook { .. } => {
            let preview_wheel = matches!(step, Step::PreviewWheel(_));
            if !script.background_owns_input() {
                script.stop(
                    &mut keys,
                    &mut mouse,
                    if preview_wheel {
                        "preview wheel requires background input ownership"
                    } else {
                        "world gestures require background input ownership"
                    },
                );
                return;
            }
            let preview_key = preview_wheel
                .then(|| {
                    observed
                        .15
                        .4
                        .as_deref()
                        .and_then(|preview| preview.input_key(&online))
                })
                .flatten();
            if (preview_wheel && preview_key.is_none())
                || (!preview_wheel
                    && ((online.enabled && scope::current(&online).is_none())
                        || online.selection.is_some()
                        || online.world().is_dead()
                        || online.world().is_unconscious()))
                || players.single().is_err()
                || cameras.single().is_err()
                || detached_camera.iter().any(|free| free)
            {
                script.stop(
                    &mut keys,
                    &mut mouse,
                    if preview_wheel {
                        "preview wheel needs the loaded selected character and attached camera"
                    } else {
                        "world gestures need an admitted player and attached camera"
                    },
                );
                return;
            }
            let Some(at) = aim.world_at() else {
                script.stop(
                    &mut keys,
                    &mut mouse,
                    if preview_wheel {
                        "preview wheel needs visible uncovered preview space"
                    } else {
                        "world gesture needs visible uncovered world space"
                    },
                );
                return;
            };
            script.pointed = script.hovering.take().or(script.pointed);
            point(script, None, &mut commands, &mut buttons);
            aim.place(&mut commands, at);
            let (held, scroll) = match &step {
                Step::WorldWheel(lines) => (false, *lines),
                _ => (true, 0.0),
            };
            script.world_gesture = Some(if let Some(listed) = preview_key {
                let Step::PreviewWheel(scroll) = &step else {
                    unreachable!()
                };
                input::world::WorldGesture::for_preview(listed, at, *scroll)
            } else {
                input::world::WorldGesture::new(&online, held, scroll)
            });
        }
        Step::FaceHeading(heading) => script.facing = Some(*heading),
        Step::Move(command, _) => {
            script.acts = vec![match command {
                MoveCommand::Forward => Act::Forward,
                MoveCommand::Back => Act::Back,
                MoveCommand::CameraForward => Act::CameraForward,
                MoveCommand::CameraBack => Act::CameraBack,
                MoveCommand::StrafeLeft => Act::StrafeLeft,
                MoveCommand::StrafeRight => Act::StrafeRight,
                MoveCommand::TurnLeft => Act::TurnLeft,
                MoveCommand::TurnRight => Act::TurnRight,
            }];
        }
        Step::Click(_) | Step::RightClick(_) | Step::ClickWith { .. } | Step::HoldClick(..) => {
            // The script pointer leaves the control a hover rested on.
            script.pointed = script.hovering.take().or(script.pointed);
            if !script.background_owns_input()
                && window.is_some_and(|window| window.cursor_position().is_some())
            {
                info!("Scripted click waits until the pointer leaves the client window");
            }
        }
        Step::Hover(target) => {
            let Some(entity) = find(*target, &buttons, &layout) else {
                script.stop(&mut keys, &mut mouse, "hover target is not visible");
                return;
            };
            if !script.background_owns_input()
                && window.is_some_and(|window| window.cursor_position().is_some())
            {
                // With the real pointer over the window there is no script
                // pointer to glide: the hover rests on the control at once,
                // even one just clicked.
                commands
                    .entity(entity)
                    .remove::<super::tooltip::ScriptPressed>();
                script.hovering = Some(entity);
                return;
            }
            // The script pointer glides there first, leaving the control
            // the last hover rested on.
            script.pointed = script.hovering.take().or(script.pointed);
        }
        Step::Report(label) => {
            report::state(
                label,
                &online,
                &observed,
                &chat,
                players.single().ok(),
                cameras.single().ok(),
                real.now(),
            );
            report::movement_state(
                label,
                &mut online,
                client,
                players.single().ok(),
                bodies.single().ok(),
                collision.as_deref().and_then(|world| world.0.as_ref()),
                &observed,
                detached_camera.single().ok(),
                real.now(),
            );
            report::surroundings(&online, &observed, real.now());
            if let Some(windows) = observed.15.3.as_deref() {
                info!(
                    label,
                    report_windows = ?windows.observe(&shown, online.world()),
                    "Script report windows"
                );
            }
            report::game_messages(&mut script.chat_seen, &chat);
            report::item_links(label, &online, &chat, &item);
            report::dialogs(label, online.world(), real.now());
            if let Some(flights) = observed.12.as_ref() {
                flights.report(label, online.world().session_id());
            }
            if let Some(socials) = observed.13.as_ref() {
                socials.report(label, real.now());
            }
            return;
        }
        Step::Sound(name) => {
            info!(name, "Script plays a sound");
            sounds.play(name, None);
            return;
        }
        Step::Screenshot(path) => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(screenshot::save(path.clone()));
            return;
        }
        Step::Quit => {
            script.stop(&mut keys, &mut mouse, "quit requested");
            script.progress.phase = Phase::Stopped;
            script.retire(&mut commands);
            exit.write(AppExit::Success);
            return;
        }
        Step::Face => {
            if face(&online, &players, &mut cameras).is_none() {
                script.stop(&mut keys, &mut mouse, "face needs a visible target");
            }
            return;
        }
        Step::Approach(..) => {
            if guide_target(script, &online, &players).is_none() {
                script.stop(&mut keys, &mut mouse, "approach needs a visible target");
                return;
            }
            script.acts = vec![Act::Forward];
        }
        Step::KeepAway(..) => {
            if guide_target(script, &online, &players).is_none() {
                script.stop(&mut keys, &mut mouse, "keep_away needs a visible target");
                return;
            }
            script.acts = vec![Act::Back];
        }
        Step::Chase(..) => {
            script.chase_needs_route = false;
            script.chase_edges = chase_route::Edges::Grounded;
            script.chase_route_reason = None;
            script.awaited = online.world().target().selected;
            script.chase_actor = script.awaited.and_then(|id| {
                Some((
                    online.world().session_id()?,
                    online.world().spawn(id)?.revision,
                ))
            });
            script.chase_seen = None;
            if guide_target(script, &online, &players).is_none() {
                script.stop(&mut keys, &mut mouse, "chase needs a visible target");
                return;
            }
        }
        Step::ApproachObject { kind, .. } => {
            script.approached = nearest_station(&online, *kind);
            if guide_object(script, &online, &players).is_none() {
                script.stop(
                    &mut keys,
                    &mut mouse,
                    "approach object found no container of that kind",
                );
                return;
            }
            script.acts = vec![Act::Forward];
        }
        Step::Walk(range, _) | Step::WalkObject { range, .. } | Step::WalkPlace { range, .. } => {
            if let Step::WalkObject { kind, .. } = &step {
                script.approached = nearest_station(&online, *kind);
                if script.approached.is_none() {
                    script.stop(
                        &mut keys,
                        &mut mouse,
                        "walk object found no container of that kind",
                    );
                    return;
                }
            }
            let scene = match walking::scene_ready(script, &online) {
                Ok(ready) => ready,
                Err(reason) => {
                    script.stop(&mut keys, &mut mouse, &reason);
                    return;
                }
            };
            if scene {
                let body = bodies.single().ok().copied();
                let world = collision
                    .as_ref()
                    .and_then(|collision| collision.0.as_ref());
                let (Some(body), Some(world)) = (body, world) else {
                    script.stop(
                        &mut keys,
                        &mut mouse,
                        "walk needs current player geometry and collision",
                    );
                    return;
                };
                if let Err(reason) = walking::prepare(
                    script,
                    &step,
                    &online,
                    client,
                    body,
                    world,
                    observed.7.as_deref(),
                    observed.4.vertical.airborne.is_some(),
                    *range,
                ) {
                    script.stop(&mut keys, &mut mouse, &reason);
                    return;
                }
            }
        }
        Step::WaitDead(_) => script.awaited = online.world().target().selected,
        // Forgets what came before: only a line from now on is news.
        Step::ForgetText => {
            script.text_mark = Some(chat.history.revision());
            return;
        }
        Step::WaitText(..)
        | Step::WaitServers
        | Step::WaitSelect
        | Step::WaitOnline
        | Step::WaitZone(_)
        | Step::WaitRelocation(_)
        | Step::Wait(_)
        | Step::WithDrops(_)
        | Step::Trace(_) => (),
    }
    script.current = Some((step, now));
}

/// A semantic menu entry's local opener lifecycle. The release is a local
/// input fact; only a later observation of `Menu::open` establishes opening.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuOpening {
    /// The guarded opener click is waiting, gliding or pressed.
    Clicking(ClickTarget),
    /// The opener's local button was released; its handler still runs later.
    Released {
        target: ClickTarget,
        since: Duration,
    },
}

/// What a step does about the EQ menu before it runs.
#[derive(Debug, PartialEq, Eq)]
enum MenuWait {
    /// The step runs as it is.
    Go,
    /// The step names an entry of the closed menu: the menu's button is
    /// clicked first.
    OpenFirst,
    /// The opener is in progress, or released but the menu has not opened yet.
    Opening,
}

/// How long an entry waits for the EQ menu to open after its button was
/// released before the script ends.
const MENU_OPEN_WAIT: Duration = Duration::from_secs(1);

/// Whether a click step's target is an entry of the EQ menu that a pointer
/// cannot reach while the menu is closed (`click window <key>`, `click
/// actions`), so the menu's own button is clicked first. The opener's own
/// pointer/focus/coverage rules still apply. Its queued time is not response
/// time: the menu opens a frame or more after the button's release, so the
/// matching entry waits from that local release up to
/// [`MENU_OPEN_WAIT`] and the script ends only when the menu stays closed.
fn opens_menu_first(
    step: &Step,
    menu_open: bool,
    opening: Option<MenuOpening>,
    now: Duration,
) -> Result<MenuWait, String> {
    let Some(target) = entry_target(step) else {
        return Ok(MenuWait::Go);
    };
    if menu_open {
        return Ok(MenuWait::Go);
    }
    match opening {
        Some(MenuOpening::Clicking(for_entry)) if for_entry == target => Ok(MenuWait::Opening),
        Some(MenuOpening::Released {
            target: for_entry,
            since,
        }) if for_entry == target => {
            if now.saturating_sub(since) < MENU_OPEN_WAIT {
                Ok(MenuWait::Opening)
            } else {
                Err("the EQ menu did not open for the click".into())
            }
        }
        _ => Ok(MenuWait::OpenFirst),
    }
}

/// The EQ menu entry a click step names, if any.
fn entry_target(step: &Step) -> Option<ClickTarget> {
    match step {
        Step::Click(target)
        | Step::RightClick(target)
        | Step::ClickWith { target, .. }
        | Step::HoldClick(target, _)
            if matches!(target, ClickTarget::Toggle(_) | ClickTarget::ActionsWindow) =>
        {
            Some(*target)
        }
        _ => None,
    }
}

/// Whether the world answered a `create` step's request since it was sent:
/// done once it created the character, and the step's failure when it
/// refused it.
/// The value this selection's generation sends for the script's starting
/// city. Scripts name the city by its Titanium choice number; a generation
/// that sends its own value for the same city (the Mac-era start-zone IDs)
/// gets that value, found through the city's name in the generation's own
/// list for this race, class and deity. A number naming no city, or a city
/// the generation does not offer this combination, goes out as written, so
/// the server's refusal is what the script sees.
fn start_zone_for(
    rules: eq_client_core::creation::Rules,
    character: &eq_client_core::creation::NewCharacter,
    pvp: u32,
) -> u32 {
    let (race, class, deity) = (character.race, character.class, character.deity);
    let named = eq_client_core::creation::Rules::Titanium
        .cities(race, class, deity, pvp)
        .into_iter()
        .find(|city| city.start_zone == character.start_zone);
    named
        .and_then(|wanted| {
            rules
                .cities(race, class, deity, pvp)
                .into_iter()
                .find(|city| city.name == wanted.name)
        })
        .map_or(character.start_zone, |city| city.start_zone)
}

fn answered(
    world: &eq_client_core::world::ClientWorld,
    before: Option<u64>,
    name: &str,
    refusal_expected: bool,
) -> Result<bool, String> {
    use eq_client_core::creation::CreationOutcome;
    let Some(answer) = world
        .creation()
        .filter(|answer| Some(answer.count) != before && answer.name == name)
    else {
        return Ok(false);
    };
    match (answer.outcome, refusal_expected) {
        (CreationOutcome::Created, false) => Ok(true),
        (CreationOutcome::Created, true) => Err(format!(
            "character {name} was created where a refusal was expected"
        )),
        (refused, false) => Err(format!("character creation refused: {refused:?}")),
        (refused, true) => {
            info!(?refused, name, "Script saw the expected creation refusal");
            Ok(true)
        }
    }
}

/// Steps run only while someone watches the window, unless the session is
/// local-only or there is none. A window counts as focused before winit
/// reports anything (and a hidden one never gets a report), so only a
/// reported focus counts.
fn may_run(unattended: bool, reported_focus: Option<bool>, window_focused: bool) -> bool {
    unattended || (reported_focus == Some(true) && window_focused)
}

/// Posts a script's AA request for this admission, or says why it can't.
fn aa_request(
    request: parse::AaRequest,
    admission: Option<u64>,
    outbox: &crate::outbox::Outbox,
    online: &crate::online::OnlineState,
) -> Result<(), String> {
    use eq_client_core::ClientCommand;
    let world = online.world();
    if admission.is_some_and(|admission| world.session_id() != Some(admission)) {
        return Err("the AA step's admission has ended".into());
    }
    outbox
        .for_script(admission)
        .post(world, |stamp| match request {
            parse::AaRequest::Train(rank_id) => {
                ClientCommand::Advancement(stamp.on(AdvancementCommand::Train { rank_id }))
            }
            parse::AaRequest::Activate(rank_id) => {
                ClientCommand::Advancement(stamp.on(AdvancementCommand::Activate {
                    rank_id,
                    target: None,
                }))
            }
            parse::AaRequest::Split(percentage) => {
                ClientCommand::Advancement(stamp.on(AdvancementCommand::SetSplit { percentage }))
            }
        })
        .map_err(|refusal| refusal.text().to_owned())
}

/// The request for a script's `gm` line: what typing the line after `#`
/// sends, on any server, through the same chat pace (6.523). The server
/// decides what the line does (6.584). On a local Titanium test session a
/// bare `depop` with a current NPC target takes the fixture helper instead,
/// which carries the admission and reconciled NPC selection to the zone's
/// send owner; without that target it goes as typed too.
fn gm_request(
    command: &str,
    local: bool,
    world: &eq_client_core::world::ClientWorld,
) -> Result<eq_client_core::ClientCommand, String> {
    use eq_client_core::{ClientCommand, OutboundChat, SpawnKind};

    let words: Vec<_> = command.split_ascii_whitespace().collect();
    let command = parse::gm_command(&words)?;
    let titanium = match world.generation() {
        eq_client_core::GameDialect::Titanium => true,
        // The fixture helpers are Titanium EQEmu's.
        eq_client_core::GameDialect::EqMac | eq_client_core::GameDialect::Rof2 => false,
    };
    if local && titanium && parse::gm_fixture(&command) {
        let selection = world
            .session_id()
            .zip(world.target_intent())
            .filter(|(_, target)| {
                target
                    .spawn_id
                    .and_then(|id| world.spawn(id))
                    .is_some_and(|spawn| spawn.state.kind == SpawnKind::Npc)
            });
        if let Some((session_id, target)) = selection {
            return Ok(ClientCommand::Target(
                Stamp {
                    session_id,
                    created: std::time::Instant::now(),
                }
                .on(TargetCommand::DepopLocalNpc { target }),
            ));
        }
    }
    Ok(ClientCommand::SendChat(OutboundChat::Say(format!(
        "#{command}"
    ))))
}

/// Whether a button of the skin's character list or a chat tab is the one
/// a click names.
fn listed_control(
    target: ClickTarget,
    (character, chat_tab): (
        Option<&super::character_select::Action>,
        Option<&super::chat::TabButton>,
    ),
) -> bool {
    use super::character_select::Action;
    match target {
        ClickTarget::ChatTab(tab) => chat_tab.is_some_and(|button| button.0 == tab),
        ClickTarget::CharacterList(click) => {
            character.is_some_and(|action| match (click, action) {
                (CharacterClick::Slot(slot), Action::Choose(chosen)) => slot == *chosen,
                (CharacterClick::Enter, Action::Enter) | (CharacterClick::Quit, Action::Quit) => {
                    true
                }
                _ => false,
            })
        }
        _ => false,
    }
}

/// The Raid window's action a scripted click names.
const fn raid(click: RaidClick) -> super::raid::RaidAction {
    use super::raid::RaidAction;
    match click {
        RaidClick::Disband => RaidAction::Disband,
        RaidClick::Lock(locked) => RaidAction::Lock(locked),
        RaidClick::Move(group) => RaidAction::Move(group),
        RaidClick::MakeLeader => RaidAction::MakeLeader,
        RaidClick::Looter(allowed) => RaidAction::Looter(allowed),
    }
}

/// Whether a control of the Training window, the confirmation dialog, a
/// skinned window's title bar or its Done button is the one a click names.
fn dialog_control(
    target: ClickTarget,
    (skill_row, train, closes, answer, title_box): (
        Option<&super::training::SkillRow>,
        bool,
        Option<&super::skinned::Closes>,
        Option<&super::confirm::AnswerButton>,
        Option<&super::skinned::TitleBox>,
    ),
    trade: Option<&super::trade::Action>,
) -> bool {
    match target {
        ClickTarget::Done(key) => done_button(key, closes, trade, title_box),
        ClickTarget::TitleBox(key, close) => title_box
            .is_some_and(|title_box| title_box.window.key() == key && title_box.close == close),
        ClickTarget::Answer(yes) => answer.is_some_and(|answer| answer.0 == yes),
        ClickTarget::Training(TrainingClick::Row(index)) => {
            skill_row.is_some_and(|row| row.index == index)
        }
        ClickTarget::Training(TrainingClick::Language(language)) => skill_row.is_some_and(|row| {
            row.subject == eq_client_core::training::TrainingSubject::Language(language)
        }),
        ClickTarget::Training(TrainingClick::Skill(skill)) => skill_row.is_some_and(|row| {
            row.subject == eq_client_core::training::TrainingSubject::Skill(skill)
        }),
        ClickTarget::Training(TrainingClick::Train) => train,
        ClickTarget::Training(TrainingClick::Done) => {
            closes.is_some_and(|closes| closes.0 == super::windows::WindowId::Training)
        }
        _ => false,
    }
}

/// Whether a control of the track window or the skills picker is the one
/// a click names: a row of either list, or Track.
fn tracking_control(
    target: ClickTarget,
    (row, track, pick): (
        Option<&super::tracking::TrackRow>,
        bool,
        Option<&super::abilities::picker::PickRow>,
    ),
) -> bool {
    match target {
        ClickTarget::TrackRow(index) => row.is_some_and(|row| row.index == index),
        ClickTarget::Track => track,
        ClickTarget::SkillRow(index) => pick.is_some_and(|row| row.index == index),
        _ => false,
    }
}

/// Whether a spellbook control is the one a click names: a list row, a
/// skin place, a page arrow or an ordering button.
fn book_control(
    target: ClickTarget,
    (row, place, turns, edit): (
        Option<&super::spellbook::BookEntry>,
        Option<&super::spellbook::BookPlace>,
        Option<&super::spellbook::TurnsPages>,
        Option<&super::book_delete::Action>,
    ),
) -> bool {
    match target {
        ClickTarget::BookRow(number) => row.is_some_and(|row| row.0 == number),
        ClickTarget::BookPlace(number) => place.is_some_and(|place| place.0 == number),
        ClickTarget::BookPage(forward) => turns.is_some_and(|turns| turns.0 == forward),
        ClickTarget::BookEdit(wanted) => edit.is_some_and(|action| *action == book(wanted)),
        _ => false,
    }
}

/// The spellbook button a scripted `book_edit` names.
const fn book(edit: BookEdit) -> super::book_delete::Action {
    use super::book_delete::Action;
    match edit {
        BookEdit::Earlier => Action::Earlier,
        BookEdit::Later => Action::Later,
        BookEdit::Delete => Action::Select,
        BookEdit::Confirm => Action::Confirm,
        BookEdit::Cancel => Action::Cancel,
    }
}

/// The loot or merchant window's action a scripted click names.
const fn trading(click: TradeClick) -> super::trade::Action {
    use super::trade::Action;
    match click {
        TradeClick::Take(place) => Action::Take { place, auto: false },
        TradeClick::TakeAll => Action::TakeAll,
        TradeClick::EndLoot => Action::EndLoot,
        TradeClick::Buy(slot) => Action::Buy(slot),
        TradeClick::Sell(slot) => Action::Sell(slot),
        TradeClick::EndShop => Action::EndShop,
        TradeClick::Choose(slot) => Action::Choose(slot),
        TradeClick::BuyChosen => Action::BuyChosen,
        TradeClick::SellChosen => Action::SellChosen,
    }
}

/// Whether a control is the button in a window's own body that closes it:
/// one that only closes the window, or the loot or merchant window's Done,
/// which ends the loot or the shopping as it closes. The title bar's close
/// box closes it too, but is `close_box`'s.
fn done_button(
    key: &str,
    closes: Option<&super::skinned::Closes>,
    trade: Option<&super::trade::Action>,
    title_box: Option<&super::skinned::TitleBox>,
) -> bool {
    use super::trade::Action;
    use super::windows::WindowId;
    let window = match (closes, trade) {
        (Some(closes), _) => closes.0,
        (None, Some(Action::EndLoot)) => WindowId::Loot,
        (None, Some(Action::EndShop)) => WindowId::Merchant,
        _ => return false,
    };
    title_box.is_none() && window.key() == key
}

/// The control a click or a hold presses, or why the script stops: none is
/// visible, or a named skin button or slider is greyed out, with the reason
/// its hover gives.
fn reach(
    target: ClickTarget,
    buttons: &Buttons,
    layout: &Layout,
    needs: &Query<&crate::outbox::Needs>,
    world: &eq_client_core::world::ClientWorld,
) -> Result<Entity, String> {
    if let ClickTarget::MapControl(crate::map::MapControl::Marker {
        admission,
        id,
        revision,
    }) = target
    {
        // A marker names the spawn the report named, or none: a reused id
        // is refused, as for a click in the scene (checklist 6.589).
        if !world.in_world() || world.session_id() != Some(admission) {
            return Err("that marker was reported in another admission".to_owned());
        }
        if world
            .spawn(id)
            .is_none_or(|spawn| spawn.revision != revision)
        {
            return Err("that spawn is gone or has changed".to_owned());
        }
    }
    // A script answers a duel's card as the player does, Yes or No: what a
    // user can do, a script can (Adam, 11-23).
    let entity = find(target, buttons, layout).ok_or("click target is not visible")?;
    match (target, needs.get(entity)) {
        // A spellbook edit needs the session to offer moving or deleting;
        // P99 holds deletion back, and the script is told so, as the
        // greyed button tells a person.
        (
            ClickTarget::Button(..) | ClickTarget::Toggle(_) | ClickTarget::BookEdit(_),
            Ok(needs),
        ) if !needs.offered(world) => Err(format!("that button is greyed out: {}", needs.reason())),
        (ClickTarget::Slider(..), Ok(needs)) if !needs.offered(world) => {
            Err(format!("that slider is greyed out: {}", needs.reason()))
        }
        _ => Ok(entity),
    }
}

/// The frontmost visible matching control in an open window. A semantic
/// action can have more than one button, such as the spellbook entry in
/// the EQ menu and the spellbook button beside the gems. Query iteration
/// order must not send the pointer to a copy under the menu's dismiss shield.
#[allow(clippy::too_many_lines)] // One arm per kind of target.
fn find(target: ClickTarget, buttons: &Buttons, layout: &Layout) -> Option<Entity> {
    let mut found = None;
    for (
        entity,
        _,
        visibility,
        slot,
        scribe,
        (store, destroy, drop),
        (row, place, (turns, book_edit), spell_gem, hot_button),
        gem,
        trade,
        tint,
        (give, character, chat_tab),
        (coins, pick, arrow, amount),
        (selector, tab, ability, attack, slash, checkbox, join, filter),
        (
            slider,
            drop_down,
            choice,
            (
                dialog,
                page,
                combine,
                map,
                (raid_row, raid_action, shows, skin_id, tracking, report_box),
            ),
        ),
    ) in buttons
    {
        let matches = match target {
            ClickTarget::ActionsWindow => selector
                .is_some_and(|selector| selector.0 == super::windows::WindowId::ActionsWindow),
            ClickTarget::Toggle(key) => selector.is_some_and(|selector| selector.0.key() == key),
            // A tab of the window's own tab box, not one on its pages.
            ClickTarget::Tab(index) => tab.is_some_and(|tab| tab.depth == 0 && tab.index == index),
            ClickTarget::Ability(page, index) => ability.is_some_and(|button| {
                use super::abilities::Page;
                button.index == index
                    && button.page
                        == match page {
                            AbilityPage::Combat => Page::Combat,
                            AbilityPage::Abilities => Page::Abilities,
                        }
            }),
            ClickTarget::Attack => attack,
            ClickTarget::Slash(command) => slash.is_some_and(|button| button.0 == command),
            ClickTarget::GroupJoin => join,
            ClickTarget::Option(toggle) => checkbox.is_some_and(|checkbox| checkbox.0 == toggle),
            ClickTarget::Filter(category) => filter.is_some_and(|button| button.0 == category),
            ClickTarget::Slider(name, _) => slider.is_some_and(|slider| slider.sets == sets(name)),
            ClickTarget::KeyFilter => drop_down.is_some_and(|drop_down| {
                drop_down.choosing() == super::skinned::Choosing::KeyFilter
            }),
            ClickTarget::BugType => drop_down
                .is_some_and(|drop_down| drop_down.choosing() == super::skinned::Choosing::BugType),
            ClickTarget::ReportBox(report) => report_box.is_some_and(|boxed| boxed.0 == report),
            ClickTarget::Choice(index) => choice.is_some_and(|choice| choice.index == index),
            ClickTarget::Answer(_)
            | ClickTarget::Training(_)
            | ClickTarget::TitleBox(..)
            | ClickTarget::Done(_) => dialog_control(target, dialog, trade),
            ClickTarget::Page(forward) => page.is_some_and(|page| page.0 == forward),
            ClickTarget::Combine(slot) => combine.is_some_and(|combine| combine.0.0 == slot),
            ClickTarget::MapEndFind => map.2,
            ClickTarget::Map(action) => map.0.is_some_and(|button| *button == action),
            ClickTarget::MapControl(control) => {
                let (_, (watch, search, marker, target, landmark, style), _) = map;
                crate::map::is_control(control, (watch, search, marker, target, landmark, style))
            }
            ClickTarget::Raid(click) => raid_action.is_some_and(|action| *action == raid(click)),
            ClickTarget::RaidRow(grouped, index) => raid_row.is_some_and(|row| {
                row.index == index
                    && row.list
                        == if grouped {
                            super::raid::RaidList::Grouped
                        } else {
                            super::raid::RaidList::Ungrouped
                        }
            }),
            ClickTarget::RaidNotesRow(index) => raid_row
                .is_some_and(|row| row.list == super::raid::RaidList::Notes && row.index == index),
            ClickTarget::TrackRow(_) | ClickTarget::Track | ClickTarget::SkillRow(_) => {
                tracking_control(target, tracking)
            }
            ClickTarget::Buff(long, index) => effects_button(shows, long, index),
            ClickTarget::Button(key, id) => {
                skin_id.is_some_and(|skin| skin.id == id && skin.window.key() == key)
            }
            ClickTarget::Scroll(key, up) => arrow.is_some_and(|arrow| {
                arrow.window.is_some_and(|window| window.key() == key) && arrow.up == up
            }),
            ClickTarget::Slot(number) => slot.is_some_and(|slot| slot.0.0 == number),
            ClickTarget::Scribe => scribe,
            ClickTarget::Store => store,
            ClickTarget::Destroy => destroy == Some(&super::inventory::destruction::Action::Select),
            ClickTarget::Drop => drop,
            ClickTarget::World { .. }
            | ClickTarget::Spawn { .. }
            | ClickTarget::Object { .. }
            | ClickTarget::Door { .. } => false,
            ClickTarget::BookRow(_)
            | ClickTarget::BookPlace(_)
            | ClickTarget::BookPage(_)
            | ClickTarget::BookEdit(_) => book_control(target, (row, place, turns, book_edit)),
            ClickTarget::SpellGem(number) => spell_gem.is_some_and(|gem| gem.0 == number),
            ClickTarget::HotButton(number) => hot_button.is_some_and(|slot| slot.0 == number),
            ClickTarget::MemorizeGem(number) => gem.is_some_and(|gem| gem.0 == number),
            ClickTarget::Trade(click) => trade == Some(&trading(click)),
            ClickTarget::Tint(number, color) => tint_control(tint, number, color),
            ClickTarget::Give => give,
            ClickTarget::ChatTab(_) | ClickTarget::CharacterList(_) => {
                listed_control(target, (character, chat_tab))
            }
            ClickTarget::Coins(place, coin) => {
                coins.is_some_and(|coins| coins.place == place && coins.coin == coin)
            }
            ClickTarget::Pick(PickButton::Amount) => amount,
            ClickTarget::Pick(button) => pick.is_some_and(|action| Some(*action) == picks(button)),
        };
        if matches && visibility.get() && displayed(entity, layout) {
            let stack = layout.get(entity).map_or(0, |(.., z)| z.map_or(0, |z| z.0));
            if found.is_none_or(|(front, _)| stack > front) {
                found = Some((stack, entity));
            }
        }
    }
    found.map(|(_, entity)| entity)
}

fn tint_control(
    action: Option<&super::inventory::colors::Action>,
    number: i32,
    color: Option<usize>,
) -> bool {
    use super::inventory::colors::Action;
    action.is_some_and(|action| match (action, color) {
        (Action::Toggle(slot), None) => slot.0 == number,
        (Action::Set(slot, index), Some(color)) => slot.0 == number && *index == color,
        _ => false,
    })
}

/// Whether a control is this button of the skin's effects windows: the
/// lasting one, or the short one.
fn effects_button(shows: Option<&super::skinned::Shows>, long: bool, index: u32) -> bool {
    use eq_client_core::buffs::EffectWindow;
    let window = if long {
        EffectWindow::Long
    } else {
        EffectWindow::Short
    };
    shows == Some(&super::skinned::Shows::Buff(window, index))
}

/// What a slider a script names sets.
const fn sets(name: SliderClick) -> super::skinned::Sets {
    use super::skinned::Sets;
    match name {
        SliderClick::Level(level) => Sets::Level(level),
        SliderClick::Quantity => Sets::Quantity,
    }
}

/// What a quantity picker's button a script names does to the amount; the
/// number box does nothing to it.
const fn picks(button: PickButton) -> Option<super::inventory::SplitAction> {
    use super::inventory::SplitAction;
    Some(match button {
        PickButton::Less => SplitAction::Less,
        PickButton::More => SplitAction::More,
        PickButton::Min => SplitAction::Minimum,
        PickButton::Max => SplitAction::Maximum,
        PickButton::Confirm => SplitAction::Confirm,
        PickButton::Cancel => SplitAction::Cancel,
        PickButton::Amount => return None,
    })
}

/// Where a glide of the script pointer stands after a frame.
enum Glided {
    /// It is still on its way.
    Moving,
    /// It is over, with the control the pointer ended over, if any.
    Over(Option<Entity>),
}

/// One frame of the script pointer's glide to the middle of `target`, begun
/// on the first from where the pointer rests: it moves the pointer and
/// gives the control under it the hover a `hover` step gives.
fn glide(
    script: &mut Script,
    (target, now): (Entity, Duration),
    (aim, commands): (&mut pointer::Aim, &mut Commands),
    buttons: &mut Buttons,
) -> Glided {
    let glide = *script.glide.get_or_insert_with(|| pointer::Glide {
        from: aim.at(),
        began: now,
        target,
        at: None,
    });
    let elapsed = now.saturating_sub(glide.began);
    // A control that moves as the pointer heads for it is followed.
    let to = glide
        .at
        .or_else(|| aim.clickable(glide.target))
        .unwrap_or(glide.from);
    let at = pointer::glide_at(glide.from, to, elapsed);
    aim.place(commands, at);
    let over = aim.under(at);
    point(script, over, commands, buttons);
    if elapsed < pointer::GLIDE {
        return Glided::Moving;
    }
    script.glide = None;
    Glided::Over(over)
}

/// One frame of scrolling `target` into view in the nearest list above it
/// that the wheel scrolls, as a player scrolls a list before clicking a row
/// it hides: true once the control shows whole in the list, at once when it
/// already does or lies in no such list. The script pointer first glides
/// just inside the list's edge nearest the control, then the wheel turns a
/// notch a frame toward it; a notch that leaves the list where it was, with
/// the control still not whole in view, is why the script stops.
fn scroll_to(
    script: &mut Script,
    (target, now): (Entity, Duration),
    (aim, commands): (&mut pointer::Aim, &mut Commands),
    buttons: &mut Buttons,
) -> Result<bool, String> {
    let Some(list) = script
        .scrolling
        .map(|scrolling| scrolling.list)
        .or_else(|| aim.wheel_list(target))
    else {
        return Ok(true);
    };
    let (Some(row), Some(view)) = (aim.rect(target), aim.rect(list)) else {
        return Ok(true);
    };
    // The wheel scrolls up and down, so only how high the control lies counts.
    let shows = row.min.y >= view.min.y - 0.5 && row.max.y <= view.max.y + 0.5;
    let up = row.min.y < view.min.y;
    if script.scrolling.is_none() {
        if shows {
            return Ok(true);
        }
        let x = row
            .center()
            .x
            .min(view.max.x - pointer::EDGE)
            .max(view.min.x + pointer::EDGE);
        let y = if up {
            view.min.y + pointer::EDGE
        } else {
            view.max.y - pointer::EDGE
        };
        script.scrolling = Some(pointer::Scrolling { list, before: None });
        script.glide = Some(pointer::Glide {
            from: aim.at(),
            began: now,
            target: list,
            at: Some(Vec2::new(x, y)),
        });
    }
    if script.glide.is_some()
        && matches!(
            glide(script, (list, now), (aim, commands), buttons),
            Glided::Moving
        )
    {
        return Ok(false);
    }
    if shows {
        script.scrolling = None;
        return Ok(true);
    }
    let scrolled = aim.scrolled(list);
    let Some(scrolling) = script.scrolling.as_mut() else {
        return Ok(true);
    };
    if scrolling
        .before
        .is_some_and(|before| before.to_bits() == scrolled.to_bits())
    {
        return Err("the target can't be scrolled into view".to_owned());
    }
    scrolling.before = Some(scrolled);
    let pixels = crate::windows::pointer::LINE_PIXELS;
    script.notch = Some((list, if up { pixels } else { -pixels }));
    Ok(false)
}

/// Rests the script pointer's hover on `over`, as a `hover` step rests it,
/// and clears the hover of the control it leaves.
fn point(
    script: &mut Script,
    over: Option<Entity>,
    commands: &mut Commands,
    buttons: &mut Buttons,
) {
    if script.pointed != over {
        if let Some(left) = script.pointed
            && let Ok((_, mut interaction, ..)) = buttons.get_mut(left)
            && *interaction == Interaction::Hovered
        {
            *interaction = Interaction::None;
        }
        if let Some(entered) = over {
            commands
                .entity(entered)
                .remove::<super::tooltip::ScriptPressed>();
        }
        script.pointed = over;
    }
    if let Some(over) = over
        && let Ok((_, mut interaction, ..)) = buttons.get_mut(over)
    {
        interaction.set_if_neq(Interaction::Hovered);
    }
}

/// A click on a thing in the scene (checklist 6.587): what it names,
/// where it has got to, where the script pointer is once it is on its way,
/// and how many clicks remain (a door takes two).
#[derive(Clone, Copy, Debug)]
struct SceneClick {
    thing: crate::target::Thing,
    stage: SceneStage,
    at: Option<Vec2>,
    clicks: u8,
}

/// Where a scene click has got to, frame by frame.
#[derive(Clone, Copy, Debug, PartialEq)]
enum SceneStage {
    /// Waiting for the scene's pick to say where the thing shows.
    Aiming,
    /// The pointer on its way: from, to (following a moving thing), since.
    Gliding(Vec2, Vec2, Duration),
    /// The button went down last frame.
    Pressed,
    /// The button came up last frame.
    Released,
}

impl SceneClick {
    fn new(thing: crate::target::Thing) -> Self {
        Self {
            thing,
            stage: SceneStage::Aiming,
            at: None,
            clicks: if matches!(thing, crate::target::Thing::Door(_)) {
                2
            } else {
                1
            },
        }
    }
}

/// One frame of a scene click under way (checklist 6.587), through the
/// scene's own pick: it aims where the pick names the thing, glides there,
/// presses as a person does, and lets go; a door takes a second click on
/// the same point. Ok(true) once done; Err(reason) when the pick names
/// something else, or nothing takes the press, and nothing was done.
fn scene_frame(
    script: &mut Script,
    (step, began, now): (&Step, Duration, Duration),
    (keys, mouse): (&mut Keyboard, &mut ButtonInput<MouseButton>),
    (aim, commands): (&mut pointer::Aim, &mut Commands),
    scene: &mut crate::target::ScenePointer,
) -> Result<bool, String> {
    let Some(mut click) = script.scene else {
        return Ok(true);
    };
    let refused = scene.refused.take();
    let acted = std::mem::take(&mut scene.acted);
    let verdict = scene.aim.take();
    match click.stage {
        SceneStage::Aiming => match verdict {
            None if now.saturating_sub(began) > MAX_WAIT => {
                return Err(click.thing.covered().to_owned());
            }
            None => {}
            Some(Err(reason)) => return Err(reason),
            Some(Ok(to)) => {
                let from = aim.at();
                aim.place(commands, from);
                click.at = Some(from);
                click.stage = SceneStage::Gliding(from, to, now);
            }
        },
        SceneStage::Gliding(from, to, since) => {
            // A thing that moves as the pointer heads for it is followed.
            let to = match &verdict {
                Some(Ok(point)) => *point,
                _ => to,
            };
            let elapsed = now.saturating_sub(since);
            let at = pointer::glide_at(from, to, elapsed);
            aim.place(commands, at);
            click.at = Some(at);
            click.stage = SceneStage::Gliding(from, to, since);
            if elapsed >= pointer::GLIDE {
                // Checked again where it lands, before the press.
                match verdict {
                    Some(Ok(_)) => {}
                    Some(Err(reason)) => return Err(reason),
                    None => return Err(click.thing.covered().to_owned()),
                }
                scene_press(script, step, keys, mouse);
                click.stage = SceneStage::Pressed;
            }
        }
        SceneStage::Pressed => {
            if let Some(reason) = refused {
                return Err(reason);
            }
            if !acted {
                // A window, a drag or a held key took the press, as it
                // would a person's.
                return Err(click.thing.covered().to_owned());
            }
            script.release_button(keys, mouse);
            click.stage = SceneStage::Released;
        }
        SceneStage::Released => {
            if let Some(reason) = refused {
                return Err(reason);
            }
            click.clicks = click.clicks.saturating_sub(1);
            if click.clicks == 0 {
                script.release_step(keys, mouse);
                return Ok(true);
            }
            // The door's second click, on the same point.
            scene_press(script, step, keys, mouse);
            click.stage = SceneStage::Pressed;
        }
    }
    script.scene = Some(click);
    Ok(false)
}

/// Presses the step's button for a scene click, with its modifiers held
/// down from the first press until the click is done.
fn scene_press(
    script: &mut Script,
    step: &Step,
    keys: &mut Keyboard,
    mouse: &mut ButtonInput<MouseButton>,
) {
    let button = if matches!(
        step,
        Step::RightClick(_) | Step::ClickWith { right: true, .. }
    ) {
        MouseButton::Right
    } else {
        MouseButton::Left
    };
    if let Step::ClickWith {
        keys: modifiers, ..
    } = step
        && script.held.is_empty()
    {
        for key in modifiers {
            keys.press(*key);
        }
        script.held.clone_from(modifiers);
    }
    keys.mark_pointer(button, None, true);
    mouse.press(button);
    script.clicked = Some(button);
}

/// The thing a scene target names, if the world still holds it as
/// reported; otherwise why the click is refused before anything moves.
fn scene_thing(
    target: ClickTarget,
    world: &eq_client_core::world::ClientWorld,
) -> Option<Result<crate::target::Thing, &'static str>> {
    use crate::target::Thing;
    let (admission, thing, known) = match target {
        ClickTarget::World { admission, x, y } => (admission, Thing::World(x, y), true),
        ClickTarget::Spawn {
            admission,
            id,
            revision,
        } => (
            admission,
            Thing::Spawn(id),
            world
                .spawn(id)
                .is_some_and(|spawn| spawn.revision == revision),
        ),
        ClickTarget::Object { admission, drop_id } => (
            admission,
            Thing::Object(drop_id),
            world.objects().entries().contains_key(&drop_id),
        ),
        ClickTarget::Door { admission, id } => (
            admission,
            Thing::Door(id),
            world.doors().entries().contains_key(&id),
        ),
        _ => return None,
    };
    Some(
        if !world.in_world() || world.session_id() != Some(admission) {
            Err("that scene target was reported in another admission")
        } else if known {
            Ok(thing)
        } else {
            Err(match thing {
                Thing::World(..) => "that world point is unavailable",
                Thing::Spawn(_) => "that spawn is gone or has changed",
                Thing::Object(_) => "that object is not in this zone's list",
                Thing::Door(_) => "that door is not in this zone's list",
            })
        },
    )
}

/// Lends the scene the script's pointer for the frame while a scene click
/// is under way; any other frame, including the first after a run stops or
/// fails, the scene reads the real pointer and nothing of the click is left.
pub(super) fn lease_scene(
    script: Option<Res<Script>>,
    scene: Option<ResMut<crate::target::ScenePointer>>,
) {
    let Some(mut scene) = scene else {
        return;
    };
    let request = script
        .and_then(|script| script.scene)
        .map(|click| crate::target::SceneRequest {
            thing: click.thing,
            at: click.at,
        });
    if request.is_some() {
        scene.request = request;
    } else if scene.request.is_some()
        || scene.aim.is_some()
        || scene.refused.is_some()
        || scene.acted
    {
        *scene = crate::target::ScenePointer::default();
    }
}

/// A click's aim this frame: none while the control the click names is
/// scrolled into view (see [`scroll_to`]) and the script pointer glides to
/// it, then that control, once the pointer has ended over it; or why the
/// script stops: the control is out of reach as [`reach`] says, cannot be
/// scrolled into view, or another control covers it where the pointer ends.
fn aim_click(
    script: &mut Script,
    (target, now): (ClickTarget, Duration),
    (aim, commands): (&mut pointer::Aim, &mut Commands),
    (buttons, layout, needs): (&mut Buttons, &Layout, &Query<&crate::outbox::Needs>),
    world: &eq_client_core::world::ClientWorld,
) -> Result<Option<Entity>, String> {
    let heading = if let Some(glide) = script.glide.filter(|_| script.scrolling.is_none()) {
        glide.target
    } else {
        let entity = reach(target, buttons, layout, needs, world)?;
        if !scroll_to(script, (entity, now), (&mut *aim, &mut *commands), buttons)? {
            return Ok(None);
        }
        entity
    };
    let Glided::Over(over) = glide(script, (heading, now), (&mut *aim, &mut *commands), buttons)
    else {
        return Ok(None);
    };
    // The click lands as it did without a pointer to glide, on the control
    // found as it lands, only if the pointer is over it.
    let entity = reach(target, buttons, layout, needs, world)?;
    if over == Some(entity) {
        Ok(Some(entity))
    } else {
        aim.report_cover(entity);
        Err("the click target is covered".to_owned())
    }
}

/// Marks a found control pressed, a slider where the setting is to go; the
/// focus system clears it next frame. No pointer rests on it, so it shows no
/// tooltip.
fn press(
    commands: &mut Commands,
    entity: Entity,
    target: ClickTarget,
    buttons: &mut Buttons,
    pointers: &mut Pointers,
) {
    commands
        .entity(entity)
        .insert(super::tooltip::ScriptPressed);
    let Ok((_, mut interaction, .., (slider, ..))) = buttons.get_mut(entity) else {
        return;
    };
    if let (ClickTarget::Slider(_, percent), Some(slider), Ok(mut pointer)) =
        (target, slider, pointers.get_mut(entity))
    {
        pointer.normalized = Some(Vec2::new(slider.across(f32::from(percent) / 100.0), 0.0));
    }
    *interaction = Interaction::Pressed;
}

/// Whether a node and every node above it are laid out, as a pointer needs
/// to reach it.
fn displayed(entity: Entity, layout: &Layout) -> bool {
    let mut next = Some(entity);
    while let Some((node, parent, _)) = next.and_then(|entity| layout.get(entity).ok()) {
        if node.display == Display::None {
            return false;
        }
        next = parent.map(ChildOf::parent);
    }
    true
}

/// Logs the doors nearest where a partial route ends, the likeliest reason it
/// ends short.
fn log_partial_route(online: &super::online::OnlineState, end: Vec3) {
    // Renderer (EQ y, EQ z, -EQ x) back to EQ x, y, z.
    let end = Vec3::new(-end.z, end.x, end.y);
    let mut doors: Vec<_> = online
        .world()
        .doors()
        .entries()
        .values()
        .map(|door| {
            let at = Vec3::new(door.position.x, door.position.y, door.position.z);
            (at.distance(end), door)
        })
        .collect();
    doors.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (distance, door) in doors.into_iter().take(5) {
        info!(
            id = door.id,
            model = %door.model,
            open_type = door.open_type,
            incline = door.incline,
            action = ?door.action,
            x = door.position.x,
            y = door.position.y,
            z = door.position.z,
            distance,
            "Script route doors"
        );
    }
}

/// How long a clicked door may take to start opening before the walk treats
/// it as locked: longer than any server's answer to a click.
const DOOR_WAIT: Duration = Duration::from_secs(3);
/// How long an opened passage may take to finish its drawn motion, and may still
/// block the way after the walk has searched around it once: the swing, a
/// quarter turn in 0.8 s at the program's rate (read R49-28b), and a second
/// to spare.
const DOOR_SWING: Duration = Duration::from_millis(1800);
/// Clicks one door may take in one walk: the first, and one more if it shut
/// again before the walker got through.
const DOOR_CLICKS: u8 = 2;

/// How often a walk's follower trace logs where it heads, at debug level.
const TRACE_EVERY: Duration = Duration::from_secs(1);

/// Where a walk last headed: the waypoint it steered toward and that
/// waypoint's index in the last search's waypoints, how many were left, and
/// the route distance still to cover.
#[derive(Clone, Copy, Debug)]
struct Following {
    toward: Vec3,
    index: usize,
    ahead: usize,
    left: f32,
    /// When the follower trace last logged.
    traced: Option<Duration>,
}

/// A renderer point as EQ x, y, z, as the server and the client's own
/// reports give positions.
fn eq_point(point: Vec3) -> [f32; 3] {
    let at = eq_client_core::world_position(point.to_array(), 0.0);
    [at.x, at.y, at.z]
}

/// The line a walk logs when following stops shortening its route: where it
/// stands, where it last headed, and what the movement samples of the last
/// second asked and moved, so one line tells a blocked walker (asked, not
/// moved) from one going round in place (moved, not net) or one not asked to
/// move at all.
fn log_stall(
    again: bool,
    (feet, height): (Vec3, f32),
    following: Option<Following>,
    controls: &super::motion::Controls,
    world: &eq_client_core::movement::CollisionWorld,
    now: std::time::Instant,
) {
    let refused = controls.sample.refused.as_deref();
    let motion = controls.sample.recent.last_second(now);
    let stance = Stance::at(world, controls, (feet, height), now);
    let feet = eq_point(feet);
    let toward = following.map(|following| eq_point(following.toward));
    let index = following.map(|following| following.index);
    let ahead = following.map(|following| following.ahead);
    let left = following.map(|following| following.left);
    let (samples, asked, moved, net) = (motion.samples, motion.asked, motion.moved, motion.net);
    if again {
        info!(
            ?refused,
            ?feet,
            ?toward,
            ?index,
            ?ahead,
            ?left,
            samples,
            asked,
            moved,
            net,
            ?stance,
            "Script walk stalled; searching again from here"
        );
    } else {
        info!(
            ?refused,
            ?feet,
            ?toward,
            ?index,
            ?ahead,
            ?left,
            samples,
            asked,
            moved,
            net,
            ?stance,
            "Script walk stalled after searching again"
        );
    }
}

/// How the player stands as the movement controller sees it, for the stall
/// lines: whether it falls and how far it has, the floor under it, the
/// zone's liquids there, and how long since a sample went out and since the
/// session answered one.
#[derive(Debug)]
#[allow(
    dead_code,
    reason = "the fields are read through Debug, in the stall lines"
)]
struct Stance {
    /// Upward velocity while the session simulates falls; None when it
    /// doesn't.
    velocity: Option<f32>,
    /// How far the feet have come down from the highest they were since
    /// they left the ground; None while they stand on it.
    fallen: Option<f32>,
    /// The floor the next step stands the feet on, in EQ z; None means it
    /// falls.
    support: Option<f32>,
    /// Where the feet come to rest below them, in EQ x, y, z.
    rest: Option<[f32; 3]>,
    /// Whether they are in deep water or lava, and whether coming to rest
    /// stays clear of both.
    submerged: bool,
    dry: bool,
    /// Whether a sample is out awaiting its answer, and why the latest
    /// frame sent none.
    waiting: bool,
    held: Option<super::motion::Held>,
    /// Seconds since the latest sample went out, since the session last
    /// answered one, and since the last sample the controls count as
    /// accepted (an answer, or a prediction paused).
    since_sent: Option<f32>,
    since_answer: Option<f32>,
    since_accepted: f32,
}

impl Stance {
    fn at(
        world: &eq_client_core::movement::CollisionWorld,
        controls: &super::motion::Controls,
        (feet, height): (Vec3, f32),
        now: std::time::Instant,
    ) -> Self {
        let since = |at: std::time::Instant| now.saturating_duration_since(at).as_secs_f32();
        let view = world.guard_view(feet, height);
        let airborne = controls.vertical.airborne.as_ref();
        Self {
            velocity: airborne.map(eq_client_core::movement::AirborneController::velocity),
            fallen: airborne
                .and_then(eq_client_core::movement::AirborneController::peak)
                .map(|peak| peak - feet.y),
            support: world
                .support(feet)
                .map(|floor| eq_point(Vec3::new(feet.x, floor, feet.z))[2]),
            rest: view.rest.map(eq_point),
            submerged: view.submerged,
            dry: view.dry,
            waiting: controls.waiting(),
            held: controls.sample.held,
            since_sent: controls.sample.last_sent.map(since),
            since_answer: controls.sample.last_answer.map(since),
            since_accepted: since(controls.sample.last_accepted),
        }
    }
}

/// How long a following walk may see no movement sample sent before it
/// says why.
const QUIET: std::time::Duration = std::time::Duration::from_secs(1);

/// Since when a following walk has seen no sample sent, and whether it has
/// said so for this pause.
#[derive(Clone, Copy)]
struct Quiet {
    since: std::time::Instant,
    said: bool,
}

/// Says once per pause, when a walk following its route has had no movement
/// sample sent for over [`QUIET`], why the latest frame held one back.
fn log_quiet(
    quiet: &mut Option<Quiet>,
    controls: &super::motion::Controls,
    now: std::time::Instant,
) {
    let mark = quiet.get_or_insert(Quiet {
        since: now,
        said: false,
    });
    if let Some(sent) = controls.sample.last_sent.filter(|sent| *sent > mark.since) {
        *mark = Quiet {
            since: sent,
            said: false,
        };
    }
    let quiet_for = now.saturating_duration_since(mark.since);
    if !mark.said && quiet_for > QUIET {
        mark.said = true;
        info!(
            reason = ?controls.sample.held,
            seconds = quiet_for.as_secs_f32(),
            waiting = controls.waiting(),
            speed = ?controls.granted.speed,
            "Script walk samples paused"
        );
    }
}

/// A walk waiting on a closed door across its next leg.
#[derive(Clone, Copy, Debug, PartialEq)]
struct DoorWait {
    id: u8,
    /// When the walk first clicked it.
    asked: Option<Duration>,
    /// When the walk last clicked it, and when it was then seen opening.
    clicked: Option<Duration>,
    opened: Option<Duration>,
    clicks: u8,
    /// Whether the walk has searched again around the door as it stands open.
    rerouted: bool,
}

/// What the walk does at a closed door this frame.
#[derive(Debug, PartialEq)]
enum DoorAction {
    Click,
    Wait,
    /// The door stands open but its leaf is in the way: search again from
    /// here, around it, as a player steps round a door that swung toward them.
    Reroute,
    /// The door is a wall for this route, for this reason.
    Refuse(&'static str),
}

impl DoorWait {
    const fn new(id: u8) -> Self {
        Self {
            id,
            asked: None,
            clicked: None,
            opened: None,
            clicks: 0,
            rerouted: false,
        }
    }

    /// `open` is the door's state as drawn (None when unknown); a click is sent
    /// only to a door shown shut, since a click toggles it. `hinge` is how far
    /// its leaf is drawn swung open, 0 to 1 (None when it is not drawn): the
    /// walk searches round an open door only once the leaf it walks against
    /// stands fully open, however slowly the frames swing it.
    fn act(
        &mut self,
        open: Option<bool>,
        hinge: Option<f32>,
        within_use: bool,
        now: Duration,
    ) -> DoorAction {
        match open {
            None => DoorAction::Refuse("its state is unknown"),
            Some(true) => {
                let since = now.saturating_sub(*self.opened.get_or_insert(now));
                let swung = hinge.is_none_or(|hinge| hinge >= 1.0);
                if swung && !self.rerouted {
                    self.rerouted = true;
                    DoorAction::Reroute
                } else if since < DOOR_SWING {
                    DoorAction::Wait
                } else if self.rerouted {
                    DoorAction::Refuse("it opened but still blocks the way")
                } else {
                    DoorAction::Refuse("it never finished swinging")
                }
            }
            Some(false) => match (self.clicked, self.opened) {
                (Some(clicked), None) if now.saturating_sub(clicked) >= DOOR_WAIT => {
                    DoorAction::Refuse("it did not open")
                }
                (Some(_), None) => DoorAction::Wait,
                _ if self.clicks >= DOOR_CLICKS => DoorAction::Refuse("it shut again"),
                _ if !within_use => DoorAction::Refuse("it is out of reach"),
                _ => {
                    self.clicks += 1;
                    self.asked.get_or_insert(now);
                    self.clicked = Some(now);
                    self.opened = None;
                    // Each opening gets its own step round the leaf.
                    self.rerouted = false;
                    DoorAction::Click
                }
            },
        }
    }
}

/// What planned a route, as the route trace line names it.
struct Planned {
    planner: &'static str,
    legs: usize,
    clear: usize,
    drops: usize,
    repaired: usize,
    fallback: &'static str,
}

impl Planned {
    fn of(planned: Option<&eq_client_core::movement::Planned>) -> Self {
        use eq_client_core::movement::{Fallback, Planned as By};
        match planned {
            Some(By::Mesh {
                legs,
                clear,
                drops,
                repaired,
                fallback,
                ..
            }) => Self {
                planner: "mesh",
                legs: *legs,
                clear: *clear,
                drops: *drops,
                repaired: repaired.len(),
                fallback: match fallback {
                    None => "none",
                    Some(Fallback::OffMesh) => "off_mesh",
                    Some(Fallback::OtherIsland) => "other_island",
                    Some(Fallback::NoCorridor) => "no_corridor",
                    Some(Fallback::Leg { .. }) => "leg",
                },
            },
            Some(By::Grid) | None => Self {
                planner: "grid",
                legs: 0,
                clear: 0,
                drops: 0,
                repaired: 0,
                fallback: "none",
            },
        }
    }
}

/// The modeled passage doors a walk may open, open or shut now: a route consults
/// them only where one blocks a step, and the walk clicks only a shut one.
fn openable_doors(online: &super::online::OnlineState) -> Vec<u8> {
    online
        .world()
        .doors()
        .entries()
        .keys()
        .copied()
        .filter(|id| route_door(online, *id))
        .collect()
}

fn route_door(online: &super::online::OnlineState, id: u8) -> bool {
    let doors = online.world().doors();
    doors.supports_use(id)
        && doors
            .entries()
            .get(&id)
            .is_some_and(|door| super::doors::route_usable(door, online.world().generation()))
}

/// The player's feet at its accepted position and the goal's position, in
/// render coordinates: the world object `object` names, or else the
/// target's soles, as [`spawn_goal`] finds them on `floors`.
fn walk_ends(
    online: &super::online::OnlineState,
    client: eq_client_assets::ui::InstalledClient,
    body: super::PlayerBody,
    object: Option<u32>,
    place: Option<&walking::PlaceGoal>,
    floors: Option<&eq_client_core::movement::CollisionWorld>,
    target: Option<u16>,
) -> Option<(Vec3, Vec3)> {
    let world = online.world();
    let player = world.player()?;
    let goal = if let Some(place) = place {
        place.current(online)?
    } else if let Some(drop_id) = object {
        Vec3::from_array(eq_client_core::render_position(
            world.objects().entries().get(&drop_id)?.position,
        ))
    } else {
        let target = &target
            .or(world.target().selected)
            .and_then(|id| world.spawn(id))?
            .state;
        spawn_goal(
            floors,
            Vec3::from_array(eq_client_core::render_position(target.position)),
            super::entities::Drawn::of(client, world, (target.race, target.gender, target.size)),
        )
    };
    let origin = Vec3::from_array(eq_client_core::render_position(player.position));
    Some((origin - Vec3::Y * body.feet_offset, goal))
}

/// Where a walk to a spawn reported at `reported` (its body's middle, in
/// render coordinates) aims: its soles, where the client draws a standing
/// one, by [`eq_client_core::drawn_feet_offset`] and then onto the floor of
/// `floors` by [`eq_client_core::grounded_soles`]. Inferred, as those are:
/// item 6.231.
fn spawn_goal(
    floors: Option<&eq_client_core::movement::CollisionWorld>,
    reported: Vec3,
    drawn: super::entities::Drawn,
) -> Vec3 {
    let soles = reported - Vec3::Y * drawn.feet();
    floors.map_or(soles, |floors| {
        Vec3::new(
            soles.x,
            eq_client_core::grounded_soles(floors, soles, drawn.size),
            soles.z,
        )
    })
}

/// The zone's nearest world container of a tradeskill kind to the player.
fn nearest_station(online: &super::online::OnlineState, kind: u8) -> Option<u32> {
    let world = online.world();
    if !crate::outbox::offered(world, eq_client_core::Capability::WorldContainers) {
        return None;
    }
    let player = world.player()?;
    eq_client_core::ground::nearest_container(world.objects(), kind, player.position)
        .map(|object| object.drop_id)
}

/// Whether a `walk object` step is done at a flat `distance` from its object:
/// within `range` it is; short of it, the end of a partial route or running
/// out of time stops the script, since a later step such as `press f` would
/// act on nothing.
fn object_walk_end(
    distance: f32,
    range: f32,
    arrived: bool,
    out_of_time: bool,
) -> Result<bool, String> {
    if distance <= range {
        Ok(true)
    } else if arrived {
        Err(format!(
            "walk object ended {distance:.1} from its object; no walkable path reaches it"
        ))
    } else if out_of_time {
        Err("walk object ran out of time".to_owned())
    } else {
        Ok(false)
    }
}

/// Points the camera from the player toward the target and returns the flat
/// distance between them, or None without a player and a known target.
fn face(
    online: &super::online::OnlineState,
    players: &Query<&Transform, With<super::Player>>,
    cameras: &mut Query<&mut super::OrbitCamera>,
) -> Option<f32> {
    let spawn = online
        .world()
        .target()
        .selected
        .and_then(|id| online.world().spawn(id).map(|spawn| &spawn.state))?;
    face_toward(spawn.position, players, cameras)
}

/// Continuous guidance requests a normal turn, leaving the camera to its owner.
fn guide_target(
    script: &mut Script,
    online: &super::online::OnlineState,
    players: &Query<&Transform, With<super::Player>>,
) -> Option<f32> {
    let spawn = online
        .world()
        .target()
        .selected
        .and_then(|id| online.world().spawn(id))?;
    guide_toward(script, spawn.state.position, players)
}

fn guide_object(
    script: &mut Script,
    online: &super::online::OnlineState,
    players: &Query<&Transform, With<super::Player>>,
) -> Option<f32> {
    let object = online
        .world()
        .objects()
        .entries()
        .get(&script.approached?)?;
    guide_toward(script, object.position, players)
}

fn guide_toward(
    script: &mut Script,
    position: eq_client_core::WorldPosition,
    players: &Query<&Transform, With<super::Player>>,
) -> Option<f32> {
    let transform = players.single().ok()?;
    let to = Vec3::from_array(eq_client_core::render_position(position)) - transform.translation;
    let flat = Vec2::new(to.x, to.z);
    script.guidance =
        (flat.length() > f32::EPSILON).then(|| eq_client_core::world_heading(flat.x.atan2(flat.y)));
    Some(flat.length())
}

/// Points the camera from the player toward a position and returns the flat
/// distance between them, or None without a player.
fn face_toward(
    position: eq_client_core::WorldPosition,
    players: &Query<&Transform, With<super::Player>>,
    cameras: &mut Query<&mut super::OrbitCamera>,
) -> Option<f32> {
    let transform = players.single().ok()?;
    let to = Vec3::from_array(eq_client_core::render_position(position)) - transform.translation;
    let flat = Vec2::new(to.x, to.z);
    if flat.length() > f32::EPSILON {
        for mut camera in cameras.iter_mut() {
            camera.yaw = super::behind(flat.x.atan2(flat.y));
        }
    }
    Some(flat.length())
}

/// Whether what a wait step waits for has arrived: the character list, or
/// the player in a zone, the one named if any, with the loading screen
/// lifted so the next step acts on the zone and not on the cover.
fn arrived(step: &Step, online: &super::online::OnlineState, covered: bool) -> bool {
    let world = online.world();
    let in_zone = world.connected() && world.player().is_some() && !covered;
    match step {
        // The character list once the player is out of the world: a camp
        // waits for its logout, not the list left from before.
        Step::WaitSelect => online.selection.is_some() && world.player().is_none(),
        Step::WaitZone(zone) => in_zone && world.zone() == *zone,
        _ => in_zone,
    }
}

/// Whether the spawn a `wait_dead` step waits on has fallen: an NPC's
/// corpse now, which the servers leave under the dying NPC's own spawn ID,
/// or gone from the zone. With nothing targeted as the step started, or
/// once its time is up, the script stops for the reason given.
fn fallen(
    world: &eq_client_core::world::ClientWorld,
    awaited: Option<u16>,
    elapsed: Duration,
    limit: Duration,
) -> Result<bool, &'static str> {
    let Some(awaited) = awaited else {
        return Err("wait_dead needs a target");
    };
    if world
        .spawn(awaited)
        .is_none_or(|spawn| spawn.state.kind == eq_client_core::SpawnKind::NpcCorpse)
    {
        Ok(true)
    } else if elapsed > limit {
        Err("the target did not die in time")
    } else {
        Ok(false)
    }
}

/// What a `chase` step does on one frame.
#[derive(Debug, PartialEq)]
enum Chase {
    /// The target died or left the zone: the chase is over.
    Caught,
    /// The time ran out with the target still alive: the chase is over.
    OutOfTime,
    /// Keep after the target, facing where it is drawn now.
    Aim(eq_client_core::WorldPosition),
}

/// One frame of a `chase` step. A chase ends only on the target's death,
/// its leaving the zone, or the time limit; otherwise it aims where the
/// target is drawn: its last report carried on as the generation's program
/// carries it, from when that report was first seen.
fn chase(
    world: &eq_client_core::world::ClientWorld,
    awaited: Option<u16>,
    seen: &mut Option<(eq_client_core::WorldPosition, Duration)>,
    elapsed: Duration,
    limit: Duration,
) -> Result<Chase, &'static str> {
    let Some(id) = awaited else {
        return Err("chase needs a target");
    };
    let spawn = match world.spawn(id) {
        Some(spawn) if spawn.state.kind != eq_client_core::SpawnKind::NpcCorpse => &spawn.state,
        _ => return Ok(Chase::Caught),
    };
    if elapsed >= limit {
        return Ok(Chase::OutOfTime);
    }
    let since = match *seen {
        Some((position, at)) if position == spawn.position => at,
        _ => {
            *seen = Some((spawn.position, elapsed));
            elapsed
        }
    };
    Ok(Chase::Aim(eq_client_core::entities::carried(
        world.generation(),
        spawn,
        elapsed.saturating_sub(since),
    )))
}

/// Whether a chase moves forward: only while its target is beyond the distance.
/// Within it the player stands, auto-attack doing the rest.
fn runs(distance: Option<f32>, range: f32) -> bool {
    distance.is_some_and(|distance| distance > range)
}

#[cfg(test)]
mod tests;
