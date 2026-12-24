//! Bounded scenarios shared by the in-game workbench and command-line runner.
//!
//! A run goes on whether or not the window has focus, has bounded time, and
//! uses the ordinary input and action paths. It waits while the player's own
//! keys or buttons are down.

#![allow(
    clippy::wildcard_imports,
    reason = "the executor's modules are one system split across files and share its names"
)]
//! While a script owns input, native UI focus is isolated without moving the
//! real pointer. Each click and hover first glides the script's own pointer to
//! its control (the `pointer` module), scrolling a list the control has
//! scrolled out of view as the wheel does, and lands only on the control under
//! it. A followed script keeps reading complete lines appended to its file, under the same limits.
//! `gm` lines, `chat`, emote, roll and `social` steps run on any server, as
//! the player's own would; the server decides what a `#` line does (6.584).
//! Only the `gm("depop")` helper for a selected NPC is local-test only.
pub(crate) mod control;
pub(crate) mod input;
use crate::controls_base::Interaction;
use crate::outbox::Issuer;
pub(crate) use eq_client_script::language;
pub use eq_client_script::parse;
pub use eq_client_script::{MAX_MINUTES, RunLength};
use eq_client_script::{execution, program, source};
pub(crate) use input::world::WorldInput;
pub(super) use input::world::apply as world_input;
#[cfg(test)]
pub(crate) use input::world::resources as world_input_resources;
pub(crate) use input::{AuthoredInput, BackgroundInput};
pub(super) use input::{install as install_input, interrupt_walk};
mod chase_route;
mod clicking;
mod continuing;
mod cursor_storage;
mod delivery;
mod doors;
mod finding;
mod frame;
mod guiding;
mod journey;
pub(crate) mod map_walk;
mod menus;
mod scene_click;
pub(super) use crate::motion::drops;
pub(crate) mod pointer;
mod report;
pub(crate) mod resize;
mod safeguards;
mod scope;
mod screenshot;
mod sight;
mod starting;
mod walking;
pub(crate) use scope::ExpectedWorld;
#[cfg(test)]
pub(crate) use walking::zone_pads;

use eq_client_core::alternate_advancement::AdvancementCommand;
use eq_client_core::{stamp::Stamp, targets::TargetCommand};
use execution::RunMode;
pub use execution::{Phase, RunEvent, RunStatus};
pub(crate) use execution::{Request, RunControl};
use program::{AppendError, QueuedStep};
pub use program::{Instruction, MAX_SOURCE_BYTES, ParseError, Program};
pub use source::read_source;

pub use parse::{
    AbilityPage, BookEdit, CharacterClick, ClickTarget, MapButton, MapControl, MapTravel,
    PickButton, PlaceDestination, RaidClick, ReportWindow, SliderClick, Step, TradeClick,
    TrainingClick, WINDOW_KEYS, names_window,
};
pub(crate) use pointer::ScriptPointer;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bevy::prelude::*;
use bevy::render::view::screenshot::Screenshot;
use bevy::window::PrimaryWindow;
use clicking::*;
use doors::*;
use finding::*;
use frame::Frame;
use guiding::*;
use menus::*;
pub(super) use scene_click::lease_scene;
use scene_click::*;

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
    /// How the walk's next stride goes, while it heads somewhere.
    stride: eq_client_movement::RouteStride,
    /// How a route's swimmer looks up or down, in radians.
    stroke: Option<f32>,
    /// The mouse button a scripted click holds down until the next frame.
    clicked: Option<MouseButton>,
    /// A bounded semantic gesture captured over visible world space.
    world_gesture: Option<input::world::WorldGesture>,
    pub(crate) resize: Option<resize::Gesture>,
    /// The control a scripted click pressed, which the pointer is over as
    /// the button is let go.
    pressed: Option<Entity>,
    answer: Option<delivery::Press>,
    declined_drop: Option<delivery::Press>,
    /// A click on a thing in the scene under way (checklist 6.587).
    scene: Option<SceneClick>,
    started: Option<Duration>,
    /// Whether this run has entered a live session that must remain connected.
    session: RunSession,
    cursor_start: Option<u64>,
    cursor_storage: Option<cursor_storage::Storage>,
    crossing: Option<safeguards::Crossing>,
    /// The walk through zones a `travel_to` step makes, one crossing at a time.
    journey: Option<journey::Journey>,
    guards: safeguards::Guards,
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
    /// `EQEmu` test server): `gm` steps may send `#` commands there.
    local: bool,
    /// The preview runs offline: no step can reach a server, and `gm` steps
    /// stay refused.
    offline: bool,
    /// How long the player lets this run go.
    length: RunLength,
    /// True only after this frame's check that the player's input is idle.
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
    /// Whether the walk under way, or the next step, is one this script picked
    /// on the map.
    map_walk: bool,
    walk_scope: Option<walking::Scope>,
    walk_generation: Option<walking::Generation>,
    /// The last times the player was moved, not walked, that the walk knows of.
    walk_moves: Option<walking::Moves>,
    /// The zone's teleporter pads and lifts, kept from one walk to the next.
    carried: Option<walking::Carried>,
    walk_waiting: Option<&'static str>,
    /// Detached camera time does not spend a destination's steering timeout.
    walk_camera_pause: Option<Duration>,
    place: Option<walking::PlaceGoal>,
    place_lookup: Option<walking::FindingExit>,
    /// The closed door the walk is opening, if any.
    door_wait: Option<DoorWait>,
    /// The lift the walk is waiting for, or riding, if any.
    lift_wait: Option<LiftWait>,
    /// Since when a walk has waited for the zone's floors and mesh.
    walk_held: Option<Duration>,
    /// Since when a walk to a zone line has stood in it.
    exit_since: Option<Duration>,
    /// Whether the last step was a walk to a zone line that took the player on.
    walked_out: bool,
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
    /// The wheel lines turned this frame at the script's pointer, upward
    /// positive.
    notch: Option<f32>,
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
            stride: eq_client_movement::RouteStride::default(),
            stroke: None,
            clicked: None,
            world_gesture: None,
            resize: None,
            pressed: None,
            answer: None,
            declined_drop: None,
            scene: None,
            started: None,
            session: RunSession::BeforeAdmission,
            cursor_start: None,
            cursor_storage: None,
            crossing: None,
            journey: None,
            guards: safeguards::Guards::default(),
            chat_seen: 0,
            text_mark: None,
            relocation_seen: None,
            follow: None,
            local: false,
            offline: false,
            length: RunLength::Default,
            owns_input: false,
            allow_drops: false,
            chase_actor: None,
            chase_needs_route: false,
            chase_edges: chase_route::Edges::Grounded,
            chase_route_reason: None,
            drop_refusal_seen: None,
            route: None,
            map_walk: false,
            walk_scope: None,
            walk_generation: None,
            walk_moves: None,
            carried: None,
            walk_waiting: None,
            walk_camera_pause: None,
            place: None,
            place_lookup: None,
            door_wait: None,
            lift_wait: None,
            walk_held: None,
            exit_since: None,
            walked_out: false,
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

    /// Builds a viewer run with the process's local/offline permissions.
    /// Replacement runs use this same path.
    #[must_use]
    pub fn for_viewer(program: Program, config: &crate::ViewerConfig, online: bool) -> Self {
        Self::from_program(program)
            .local_session(config.local_session)
            .offline_preview(!online)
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
            || !self.owns_input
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

    /// Whether the script's pointer, its carried overlay and its hit test stand
    /// in for the real pointer's.
    pub(crate) fn background_owns_input(&self) -> bool {
        self.owns_input && !self.walking()
    }

    /// Whether the script's own pointer is the one in use this frame.
    pub(crate) fn points(&self) -> bool {
        input::owns_ui_focus(self)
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

    /// Whether a walk moves the character now: one paused leaves them to the
    /// player.
    pub(crate) fn walks_character(&self) -> bool {
        self.walking() && self.progress.phase.active() && !matches!(self.mode, RunMode::Paused(_))
    }

    /// The movement commands the script holds itself.
    pub(crate) fn acts(&self) -> &[Act] {
        &self.acts
    }

    /// The keys the script holds that the player does not.
    pub(crate) fn holds_alone(
        &self,
        player: Option<&input::BackgroundInput>,
    ) -> impl Iterator<Item = KeyCode> {
        self.held
            .iter()
            .chain(&self.latched)
            .copied()
            .filter(move |key| !player.is_some_and(|input| input.keys.contains(key)))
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

    /// Consume a proposal's refusal once. Direct chase gets a route attempt, and
    /// a route goes round a ledge that it turns out to lead down too deep;
    /// any other unsafe proposal stops the script with its actual reason.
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
        } else if self
            .route
            .as_mut()
            .is_some_and(eq_client_core::movement::Route::shun_ledge)
        {
            self.progress
                .event(format!("Walk looks for a way round: {reason}"));
            Some(DropResponse::FindRoute)
        } else {
            Some(DropResponse::Stop(reason))
        }
    }

    /// The heading a `face` step turns the player to.
    pub(crate) const fn facing(&self) -> Option<f32> {
        self.facing
    }

    /// The look a route's swimmer strokes with.
    pub(crate) const fn stroke(&self) -> Option<f32> {
        self.stroke
    }

    /// How the walk along a route strides.
    pub(crate) const fn stride(&self) -> eq_client_movement::RouteStride {
        self.stride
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
    pub(crate) fn pause_for_test(&mut self) {
        self.mode = RunMode::Paused(Duration::ZERO);
        self.progress.phase = Phase::Paused;
        self.acts.clear();
        self.guidance = None;
    }

    #[cfg(test)]
    pub(crate) fn guide_for_test(&mut self, heading: f32) {
        self.guidance = Some(heading);
    }

    #[cfg(test)]
    pub(crate) fn stride_for_test(mut self, stride: eq_client_movement::RouteStride) -> Self {
        self.stride = stride;
        self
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

    /// Records in the run's log what became of its step.
    pub(crate) fn note(&mut self, message: String) {
        self.progress.event(message);
    }

    #[cfg(test)]
    pub(crate) fn last_event(&self) -> Option<&str> {
        self.progress
            .events()
            .back()
            .map(|event| event.message.as_str())
    }

    fn cursor_event(&mut self, message: &'static str) {
        self.progress.event(message);
        info!(line = ?self.progress.line(), "{message}");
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
        self.resize = None;
        for key in self.held.drain(..) {
            if !self.latched.contains(&key) {
                keys.release(key);
            }
        }
        self.acts.clear();
        self.facing = None;
        self.guidance = None;
        self.stride = eq_client_movement::RouteStride::default();
        self.stroke = None;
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
        // A walk into a zone line is meant to leave that world, and a run that
        // ends with one has no more use for it.
        let over = match &self.current {
            Some((step, _)) => walking::exit_of(step)
                .is_some_and(|exit| walking::taken(self, online, exit) != walking::Taken::No),
            None => self.walked_out && self.follow.is_none() && self.exhausted(),
        };
        if over {
            return Ok(None);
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
        self.allow_drops = false;
        self.crossing = None;
        self.journey = None;
        self.steps.clear();
        self.language = None;
        self.follow = None;
        self.progress.finish(Phase::Failed, reason);
        info!("Script stopped: {reason}");
    }

    /// A walk can't go on. A journey leaves that crossing out and looks for
    /// another way from here; any other walk ends the script.
    fn walk_failed(
        &mut self,
        keys: &mut Keyboard,
        mouse: &mut ButtonInput<MouseButton>,
        reason: &str,
    ) {
        let shut = self
            .route
            .as_ref()
            .is_some_and(eq_client_core::movement::Route::met_shut_door);
        let reason = if shut {
            &format!("{reason}; a door on the way did not open and may be locked")
        } else {
            reason
        };
        let walking = self
            .crossing
            .as_ref()
            .is_some_and(safeguards::Crossing::at_source);
        if !walking || !self.journey.as_mut().is_some_and(journey::Journey::shut) {
            self.stop(keys, mouse, reason);
            return;
        }
        self.release(keys, mouse);
        self.clear_world_step();
        self.crossing = None;
        self.progress
            .event(format!("Looking for another way: {reason}"));
        info!("Script journey looks for another way: {reason}");
    }

    /// Forget only work and UI targets belonging to the previous world.
    /// The script's choice about drops belongs to the run, across crossings.
    fn clear_world_step(&mut self) {
        self.answer = None;
        self.declined_drop = None;
        self.current = None;
        self.hovering = None;
        self.pointed = None;
        self.menu_opening = None;
        self.following = None;
        self.door_wait = None;
        self.lift_wait = None;
        self.walk_held = None;
        self.exit_since = None;
        self.quiet = None;
        self.search_frames = None;
        self.chase_seen = None;
        self.owns_input = false;
        self.route = None;
        self.walk_scope = None;
        self.walk_generation = None;
        self.walk_moves = None;
        self.carried = None;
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
        // A menu entry that waits for its menu has already passed the check, and
        // so has a journey under way.
        if self.menu_opening.is_some() || self.journey.is_some() {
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
            Has<super::inventory::quantity::AmountBox>,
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
            Option<(
                &'static super::skinned::SkinSlider,
                Has<super::inventory::quantity::AmountSlider>,
            )>,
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
                    Has<super::map::MapCanvas>,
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
                        Option<&'static super::task_offer::TaskRow>,
                    ),
                    (
                        Option<&'static super::report_windows::ReportBox>,
                        Option<&'static Named>,
                    ),
                ),
            ),
        ),
    ),
>;

/// The target a script names this control by. A control that carries it needs
/// no component of its own in [`Buttons`].
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Named(pub(crate) ClickTarget);

/// Where the pointer is over each control that reads it, set for the script's.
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

/// What a step drives besides the world: chat, the front end,
/// sounds and the EQ menu's state.
type Services<'w> = (
    ResMut<'w, super::chat::ChatState>,
    ResMut<'w, eq_client_state::asks::Asks>,
    Res<'w, super::chat::commands::SlashCommands>,
    ResMut<'w, super::login::FrontEnd>,
    ResMut<'w, super::sounds::Sounds>,
    Res<'w, super::windows::menu::Menu>,
    ResMut<'w, super::windows::Shown>,
    ResMut<'w, super::items::ItemState>,
    Option<ResMut<'w, crate::inventory::InventoryState>>,
);

/// The effective choices shown in a script report, including launch overrides.
pub(crate) fn reported_toggles(state: &crate::options::OptionsState) -> Vec<(&'static str, bool)> {
    eq_client_core::options::Toggle::all()
        .map(|toggle| (toggle.key(), state.options.get(toggle)))
        .collect()
}

type Observed<'w, 's> = (
    Res<'w, super::hud::HudState>,
    ResMut<'w, crate::outbox::Outbox>,
    ResMut<'w, super::trade::TradeState>,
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
        crate::skills::ListInputs<'w>,
        Query<
            'w,
            's,
            (
                &'static crate::options_windows::pack_options::Line,
                &'static Text,
            ),
        >,
        Option<Res<'w, super::doors::Models>>,
        Option<ResMut<'w, crate::zone_ways::ZoneWays>>,
        Query<'w, 's, &'static crate::motion::body_model::Selected, With<super::Player>>,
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
}

/// Holds again what the script holds after [`crate::keys::release_on_focus_loss`]
/// let go of it, with no new press: that would repeat actions and type text.
fn restore<'a, T: Copy + Eq + std::hash::Hash + Send + Sync + 'static>(
    input: &mut ButtonInput<T>,
    held: impl IntoIterator<Item = &'a T>,
) {
    for &held in held {
        if !input.pressed(held) {
            input.press(held);
            input.clear_just_pressed(held);
            input.clear_just_released(held);
        }
    }
}

/// A new world observation can arrive between `PreUpdate` injection and `Update`'s
/// input handlers. Withdraw synthetic edges and typed presses before those
/// handlers can reinterpret them in a different admission/zone.
pub(super) fn guard_scope(
    mut commands: Commands,
    script: Option<ResMut<Script>>,
    (online, inventory, mut outbox): (
        Res<crate::online::OnlineState>,
        Option<Res<crate::inventory::InventoryState>>,
        ResMut<crate::outbox::Outbox>,
    ),
    (mut keys, mut mouse): Input,
    mut buttons: Buttons,
    real: crate::real_clock::RealClock,
    delivery: delivery::Check,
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
        if let Some(admission) = script.cursor_start.take() {
            if online.world().session_id() != Some(admission) {
                return Some("Admission changed during cursor setup".to_owned());
            }
            if let Some(storage) = &script.cursor_storage {
                if let Err(code) = storage.initial(&online) {
                    return Some(format!("Cursor setup changed: {code}"));
                }
            } else if let Some(code) = control::cursor_setup(&online, inventory.as_deref()).blocked
            {
                return Some(format!("Cursor setup changed: {code}"));
            }
        }
        let transferring = script
            .crossing
            .as_ref()
            .is_some_and(|crossing| crossing.transferring(&online));
        script
            .guards
            .refusal(&online, real.now(), transferring)
            .map(str::to_owned)
    });
    let reason = if reason.is_none() && !changing {
        match delivery.verify(
            &mut script,
            &online,
            &buttons,
            &mouse,
            keys.authored.as_deref(),
        ) {
            Ok(()) => return,
            Err(reason) => Some(reason.to_owned()),
        }
    } else {
        reason
    };
    // Nothing of the run's is left to send for.
    outbox.issue_for(Issuer::Player);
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
    // A movement key can already have ended the run and cleared its
    // crossing while removal of the script is still queued. Withdraw
    // its input as usual, but keep the failure that ended it.
    if let Some(reason) = &reason
        && script.progress.phase != Phase::Failed
    {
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
                if let Some(mut holds) = world.get_resource_mut::<crate::clicks::Holds>() {
                    holds.cancel_target(target);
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
#[allow(clippy::too_many_arguments)]
pub(super) fn drive(
    commands: Commands,
    time: Res<Time<Real>>,
    script: Option<ResMut<Script>>,
    input: Input,
    online: ResMut<super::online::OnlineState>,
    (chat, asks, slash, front, sounds, menu, shown, item, inventory): Services,
    observed: Observed,
    players: Query<&'static Transform, With<super::Player>>,
    bodies: Query<&'static super::PlayerBody, With<super::Player>>,
    (collision, bare_terrain): (
        Option<Res<super::Collision>>,
        Option<Res<crate::scene_collision::BareTerrain>>,
    ),
    cameras: Query<&'static mut super::OrbitCamera>,
    (buttons, layout, pointers, needs, aim, scene): (
        Buttons,
        Layout,
        Pointers,
        Query<&'static crate::outbox::Needs>,
        pointer::Aim,
        Option<ResMut<crate::target::ScenePointer>>,
    ),
    (
        windows,
        settings,
        control,
        detached_camera,
        real,
        bridge,
        inspect_editors,
        raid_editors,
        messages,
    ): DriverContext,
    exit: MessageWriter<AppExit>,
) {
    run(
        commands,
        time,
        script,
        input,
        online,
        (
            chat, asks, slash, front, sounds, menu, shown, item, inventory,
        ),
        observed,
        players,
        bodies,
        (collision, bare_terrain),
        cameras,
        (buttons, layout, pointers, needs, aim, scene),
        (
            windows,
            settings,
            control,
            detached_camera,
            real,
            bridge,
            inspect_editors,
            raid_editors,
            messages,
        ),
        exit,
    );
}

/// The executor's frame, with every borrow of the world under one lifetime
/// so the frame's halves can share them.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn run<'w, 's>(
    mut commands: Commands<'w, 's>,
    time: Res<'w, Time<Real>>,
    script: Option<ResMut<Script>>,
    input: Input<'w, 's>,
    mut online: ResMut<'w, super::online::OnlineState>,
    (mut chat, mut asks, slash, mut front, mut sounds, menu, mut shown, mut item, mut inventory): Services<'w>,
    mut observed: Observed<'w, 's>,
    players: Query<'w, 's, &'static Transform, With<super::Player>>,
    bodies: Query<'w, 's, &'static super::PlayerBody, With<super::Player>>,
    (collision, bare_terrain): (
        Option<Res<'w, super::Collision>>,
        Option<Res<'w, crate::scene_collision::BareTerrain>>,
    ),
    mut cameras: Query<'w, 's, &'static mut super::OrbitCamera>,
    (mut buttons, layout, mut pointers, needs, mut aim, mut scene): (
        Buttons<'w, 's>,
        Layout<'w, 's>,
        Pointers<'w, 's>,
        Query<'w, 's, &'static crate::outbox::Needs>,
        pointer::Aim<'w, 's>,
        Option<ResMut<'w, crate::target::ScenePointer>>,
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
    ): DriverContext<'w, 's>,
    mut exit: MessageWriter<'w, AppExit>,
) {
    let (mut keys, mut mouse) = input;
    if let Some(authored) = &mut keys.authored {
        **authored = AuthoredInput::default();
    }
    observed.1.issue_for(Issuer::Player);
    let Some(mut script) = script else {
        return;
    };
    // The previous Update has dispatched the answer and presented its result.
    // Verify it before the program can advance, pause or claim completion.
    if let Some(press) = script.declined_drop.take() {
        if let Err(reason) = press.check_decline(
            online.world(),
            inventory.as_deref(),
            observed.9.as_deref(),
            &shown,
            &buttons,
            &layout,
        ) {
            script.stop(&mut keys, &mut mouse, reason);
            script.retire(&mut commands);
            return;
        }
        script.cursor_event("Drop declined and cursor retained");
    }
    // Let the first receive and guard pass run before dispatching any command.
    if script.cursor_start.is_some() {
        return;
    }
    let client = settings.map_or_else(Default::default, |settings| settings.0.installed_client);
    // Plain borrows of the fields, so a walk can hold its route and note
    // where it heads at once.
    let script = &mut *script;
    // Lines from before the run are never news to it.
    script.text_mark.get_or_insert(chat.history.revision());
    if let Some(gesture) = &mut script.world_gesture {
        gesture.clear_frame();
    }
    script.notch = None;
    script.stepped_social = false;
    let now = time.elapsed();
    match script.drop_response(observed.3.sample.script_drop_refused.as_ref()) {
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
            safeguards::Stage::Source => {
                if crossing.came_out_here(&online) {
                    let reason = "the zone line led to another place in the same zone";
                    script.walk_failed(&mut keys, &mut mouse, reason);
                }
                return;
            }
            stage => {
                script.cancel_press(&mut buttons, &mut commands);
                script.release(&mut keys, &mut mouse);
                script.clear_world_step();
                if let Some(crossing) = &mut script.crossing {
                    crossing.release_source();
                }
                if let safeguards::Stage::Destination(scope) = stage
                    && let Some(player) = online.world().player()
                    && !observed.4.as_ref().is_some_and(|loading| loading.covered())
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
    let native_busy = keys.background.as_ref().is_some_and(|state| state.busy());
    script.owns_input = !native_busy || script.walking();
    if script.background_owns_input() {
        // The player gives no input this frame, so what it sends is the run's.
        observed
            .1
            .issue_for(Issuer::Script(script.chat_admission()));
    }
    if script.owns_input {
        restore(&mut keys.state, script.held.iter().chain(&script.latched));
        restore(&mut mouse, &script.clicked);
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
    if script.cursor_storage.is_some() && script.mode == RunMode::PauseRequested {
        script.advance(now);
        return;
    }
    if let Some(storage) = &mut script.cursor_storage {
        if native_busy {
            return;
        }
        match storage.advance(
            now,
            &mut online,
            inventory.as_deref_mut(),
            &observed.1,
            observed.9.as_deref(),
        ) {
            Ok(false) => return,
            Ok(true) => {
                script.cursor_storage = None;
                script.cursor_event("Cursor storage settled");
            }
            Err(reason) => {
                script.stop(&mut keys, &mut mouse, reason);
                script.retire(&mut commands);
                return;
            }
        }
    }
    // A window that closes under a resting pointer takes the hover with it.
    if let Some(entity) = script.hovering
        && !displayed(entity, &layout)
    {
        script.hovering = None;
        if let Ok((_, mut interaction, ..)) = buttons.get_mut(entity) {
            interaction.set_if_neq(Interaction::None);
        }
    }
    // The focus system clears a hover no pointer is over; a hovered control
    // stays hovered.
    if script.background_owns_input()
        && let Some(entity) = script.hovering
        && let Ok((_, mut interaction, ..)) = buttons.get_mut(entity)
    {
        interaction.set_if_neq(Interaction::Hovered);
    }
    // The focus system forgets where a pointer it does not own is too.
    if let Some(entity) = script.pressed {
        rest(entity, &aim, &mut pointers);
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
        // last release: an id reused mid-click is refused, not clicked. An
        // object picked up by the click leaves the ground, which is no fault.
        let picked_up = script
            .scene
            .is_some_and(|click| click.picked_up(scene.acted));
        let named = match &step {
            Step::Click(target) | Step::RightClick(target) | Step::ClickWith { target, .. } => {
                scene_thing(*target, online.world())
            }
            _ => None,
        };
        if let Some(Err(reason)) = named.filter(|_| !picked_up) {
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
    // Remember the input before release_step clears it. A held click can
    // finish in continuing::finished below. Select uses Enter to choose a row.
    let release_frame =
        script.clicked.is_some() || matches!(script.current, Some((Step::Select(_), _)));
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
        if let Some((Step::Click(ClickTarget::Button("selector", clicked)), _)) = script.current
            && let Some(MenuOpening::Clicking { target, opener }) = script.menu_opening
            && clicked == opener
        {
            // The click's pointer wait and glide have their own bounds.
            // The response budget starts only now, before this frame's
            // ordinary click/menu handlers observe the release.
            script.menu_opening = Some(MenuOpening::Released {
                target,
                opener,
                since: now,
            });
        }
        let social_button = matches!(
            script.current,
            Some((Step::Click(ClickTarget::Button("actions-window", id))
                | Step::ClickWith {target: ClickTarget::Button("actions-window",id), ..}, _))
                if id.starts_with("ASP_SocialButton")
        );
        if social_button {
            script.stepped_social =
                matches!(script.mode, RunMode::PauseRequested | RunMode::OneStep);
        }
        if matches!(script.current, Some((Step::ClickWith { .. }, _))) {
            // The control still sees the click's own modifiers on release.
            // Let them go on the next frame as for a one-frame key press.
            script.release_button(&mut keys, &mut mouse);
            script.current = Some((Step::Press(script.held.clone()), now));
            return;
        }
        script.release_step(&mut keys, &mut mouse);
        script.current = None;
    }
    let mut frame = Frame {
        commands: &mut commands,
        time: &time,
        script,
        keys: &mut keys,
        mouse: &mut mouse,
        online: &mut online,
        chat: &mut chat,
        asks: &mut asks,
        slash: &slash,
        front: &mut front,
        sounds: &mut sounds,
        menu: &menu,
        shown: &mut shown,
        item: &mut item,
        observed: &mut observed,
        players: &players,
        bodies: &bodies,
        collision: &collision,
        bare_terrain: &bare_terrain,
        cameras: &mut cameras,
        buttons: &mut buttons,
        layout: &layout,
        pointers: &mut pointers,
        needs: &needs,
        aim: &mut aim,
        scene: &mut scene,
        windows: &windows,
        control: &mut control,
        detached_camera: &detached_camera,
        real: &real,
        bridge: &mut bridge,
        inspect_editors: &mut inspect_editors,
        raid_editors: &mut raid_editors,
        messages: &messages,
        exit: &mut exit,
        client,
        now,
        window,
        native_busy,
    };
    if let Some((step, since)) = frame.script.current.clone()
        && !continuing::finished(frame.again(), &step, since)
    {
        return;
    }
    // Let the UI handle the release before another instruction can change
    // the modifiers, read the menu state or retire the script.
    if !release_frame {
        starting::next(frame);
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

/// Posts a script's AA request for this admission, or says why it can't. The
/// answer is what the chat says of a rank that isn't on offer now.
fn aa_request(
    request: parse::AaRequest,
    admission: Option<u64>,
    outbox: &crate::outbox::Outbox,
    online: &mut crate::online::OnlineState,
    now: std::time::Instant,
) -> Result<Option<&'static str>, String> {
    use eq_client_core::ClientCommand;
    let world = online.world();
    if admission.is_some_and(|admission| world.session_id() != Some(admission)) {
        return Err("the AA step's admission has ended".into());
    }
    let outbox = outbox.for_script(admission);
    let command = match request {
        parse::AaRequest::Train(rank_id) => {
            return crate::purchases::train(online, &outbox, rank_id, now).map_err(str::to_owned);
        }
        // No window of the client asks for these two yet.
        parse::AaRequest::Activate(rank_id) => AdvancementCommand::Activate {
            rank_id,
            target: None,
        },
        parse::AaRequest::Split(percentage) => AdvancementCommand::SetSplit { percentage },
    };
    outbox
        .post(world, |stamp| ClientCommand::Advancement(stamp.on(command)))
        .map(|()| None)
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
    let titanium = crate::generations::dialect(world.generation()).gm_fixtures;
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

#[cfg(test)]
mod tests;
