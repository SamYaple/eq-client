//! The in-client scenario workbench. Documents, execution and presentation stay
//! separate; the command-line runner and this window use the same `Script`.

use crate::controls_base::Interaction;
mod editor;
mod help;
#[cfg(test)]
mod hotbar_tests;
mod icons;
mod input;
mod lengths;
mod library;
mod view;

use crate::keys::Holder;
use std::path::PathBuf;

use bevy::{input_focus::InputFocus, prelude::*, text::EditableText};

use crate::{
    background::Background,
    script::{Phase, Request, RunControl, RunStatus, Script},
    windows::{Shown, WindowId},
};
use document::Document;
use eq_client_script::workbench::{breakpoints, document, syntax};

/// Loads a hotbutton's saved file with the Scripts library's normal path rules.
pub(crate) fn hotbutton_program(
    path: &std::path::Path,
    root: &std::path::Path,
) -> Result<crate::script::Program, String> {
    library::prepare(root, path, false)?;
    let source = crate::script::read_source(path).map_err(|error| error.to_string())?;
    let program = crate::script::Program::parse(&source, path.parent().unwrap_or(root))
        .map_err(|error| error.to_string())?;
    if program.statement_count() == 0 {
        return Err("This script has no statements.".into());
    }
    Ok(program)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Editor,
    Execution,
    Help,
}

#[derive(Clone, Debug)]
enum Replace {
    New,
    Open(PathBuf),
}

enum FileResult {
    Open(Result<(PathBuf, String), String>),
    Save(Result<(PathBuf, String), String>),
}

/// Why Run to cursor and dots leave alone a run started elsewhere.
const FOREIGN_RUN: &str = "This run was not started from the editor's script; Run to cursor and dots apply only to runs started here.";

#[derive(Resource, Default)]
struct Workbench {
    library: library::Library,
    library_collapsed: bool,
    document: Document,
    path: String,
    tab: Tab,
    help_page: usize,
    message: String,
    confirm: Option<Replace>,
    job: Background<FileResult>,
    generation: u64,
    /// Replaces the widgets only when the document itself was loaded or reset.
    revision: u64,
    /// The editor caret's line, for Run to cursor.
    caret_line: Option<usize>,
    /// The statement line picked in the Execution source while paused;
    /// Run to cursor goes there instead of the caret. Each run starts
    /// without one.
    run_target: Option<usize>,
    /// Rows the Execution source is scrolled from following the next line,
    /// negative towards the top; the run's next step returns it to 0.
    source_scroll: isize,
    /// The run length the next Run uses: the launch's
    /// `--script-run-length`, the default unless given, until the player
    /// chooses another with the selector.
    run_length: crate::script::RunLength,
}

impl Workbench {
    fn hotbutton(
        &self,
        bindings: &mut crate::hud::hotbar::Bindings,
    ) -> Result<crate::hud::hotbar::Action, String> {
        if self.document.dirty() {
            return Err("Save your edits before making a script hotbutton.".into());
        }
        let path = self
            .document
            .path
            .as_ref()
            .ok_or("Save this script as an .eqscript file first.")?;
        if self.library.path(&self.path)? != *path {
            return Err("Save or reload the named file before making its hotbutton.".into());
        }
        bindings.script_binding(path.clone()).map_err(str::to_owned)
    }

    fn busy(&self) -> bool {
        self.job.pending(Some(self.generation))
    }

    /// Whether the run shows this document's text, so the document's
    /// statement lines, caret and dots describe it. A run started from the
    /// command line or the control protocol has a source of its own.
    fn describes(&self, status: &RunStatus) -> bool {
        status.source() == self.document.text
    }

    fn replace(&mut self, action: Replace) {
        if self.document.dirty() {
            self.confirm = Some(action);
            self.message = "Unsaved edits. Choose Discard edits to continue, or Cancel.".into();
        } else {
            self.replace_now(action);
        }
    }

    fn replace_now(&mut self, action: Replace) {
        self.generation = self.generation.wrapping_add(1);
        self.confirm = None;
        match action {
            Replace::New => {
                self.document = Document::new(String::new(), None);
                self.path.clear();
                self.revision = self.revision.wrapping_add(1);
                self.message = "New document. Enter a file path to save it.".into();
            }
            Replace::Open(path) => {
                self.message = "Reading script…".into();
                let root = self.library.root.clone();
                self.job.start(self.generation, move || {
                    FileResult::Open((|| {
                        if let Some(root) = root.filter(|root| path.starts_with(root)) {
                            library::prepare(&root, &path, false)?;
                        }
                        document::read(&path).map(|text| (path, text))
                    })())
                });
            }
        }
    }

    fn save(&mut self) {
        if self.path.trim().is_empty() {
            self.message = "Enter a script name, such as tests/camera.eqscript.".into();
            return;
        }
        let path = match self.library.path(&self.path) {
            Ok(path) => path,
            Err(error) => {
                self.message = error;
                return;
            }
        };
        let Some(root) = self.library.root.clone() else {
            return;
        };
        let save = self.document.save(path.clone());
        self.generation = self.generation.wrapping_add(1);
        self.message = "Saving script…".into();
        self.job.start(self.generation, move || {
            FileResult::Save(library::prepare(&root, &path, true).and_then(|()| save.write()))
        });
    }
}

/// The editor's own keyboard systems and its path box, without the window.
#[cfg(test)]
pub(crate) fn path_box(app: &mut App) -> Entity {
    use bevy::ecs::system::RunSystemOnce;
    app.init_resource::<Workbench>()
        .init_resource::<Assets<Font>>()
        .add_systems(
            PreUpdate,
            input::forward
                .after(bevy::input::InputSystems)
                .before(bevy::input_focus::InputFocusSystems::Dispatch),
        )
        .add_systems(Update, claim_keyboard.before(crate::chat::input));
    app.world_mut().run_system_once(view::spawn).unwrap();
    let world = app.world_mut();
    world
        .query::<(Entity, &view::Field)>()
        .iter(world)
        .find_map(|(entity, field)| matches!(field, view::Field::Path).then_some(entity))
        .unwrap()
}

/// Installs the workbench on every launch, independent of CLI script options.
pub(crate) fn install(app: &mut App) {
    seed(app);
    editor::install(app);
    lengths::install(app);
    app.add_systems(Startup, view::spawn)
        .add_systems(
            PreUpdate,
            (release_running_editor, input::forward)
                .chain()
                .after(bevy::input::InputSystems)
                .after(crate::bazaar::native_focus)
                .before(bevy::input_focus::InputFocusSystems::Dispatch)
                .before(crate::script::drive),
        )
        .add_systems(
            Update,
            claim_keyboard
                .before(crate::character_create::input)
                .before(crate::chat::input)
                .in_set(crate::Stage::Typing),
        )
        .add_systems(
            PostUpdate,
            (read_fields, library::actions, controls)
                .chain()
                .after(bevy::text::EditableTextSystems)
                .after(bevy_egui::EguiPostUpdateSet::EndPass),
        )
        .add_systems(
            Update,
            (
                library::poll,
                poll,
                library::draw,
                view::refresh,
                view::length_label,
                view::scroll,
                library::rewind,
            )
                .chain()
                .in_set(crate::Stage::Present),
        );
}

/// Construct launch state independently of the native editor surface.
fn seed(app: &mut App) {
    let config = &app.world().resource::<crate::ViewerSettings>().0;
    let mut workbench = Workbench {
        run_length: config.script_run_length,
        ..Workbench::default()
    };
    workbench.library.root = config
        .eq_directory
        .as_ref()
        .map(|directory| directory.join("Scripts"));
    if let Some(program) = &config.script {
        workbench.document = Document::new(program.source().to_owned(), config.script_path.clone());
        workbench.path = config
            .script_path
            .as_ref()
            .map_or_else(String::new, |path| workbench.library.relative(path));
        workbench.tab = Tab::Execution;
    }
    if config.script_editor {
        app.world_mut()
            .resource_mut::<Shown>()
            .open(WindowId::Scripts);
    }
    app.insert_resource(workbench);
}

/// Script-injected keys must never be interpreted as edits to their own source.
fn release_running_editor(
    script: Option<Res<Script>>,
    state: Res<Workbench>,
    fields: Query<&view::Field>,
    mut focus: ResMut<InputFocus>,
) {
    if focus
        .get()
        .and_then(|entity| fields.get(entity).ok())
        .is_some_and(|field| !keeps_keyboard(field, script.as_deref(), state.busy()))
    {
        focus.clear();
    }
}

/// Whether a field may hold the keyboard. During a run only a paused run's
/// source does: read-only, for its caret and dots, and it still keeps the
/// keys from movement and the game's bindings.
fn keeps_keyboard(field: &view::Field, script: Option<&Script>, busy: bool) -> bool {
    !busy
        && script.is_none_or(|script| {
            matches!(field, view::Field::Source) && script.status().phase() == Phase::Paused
        })
}

fn read_fields(
    fields: Query<(&view::Field, &EditableText), Changed<EditableText>>,
    mut state: ResMut<Workbench>,
    script: Option<Res<Script>>,
) {
    if script.is_some() || state.busy() {
        return;
    }
    for (field, editor) in &fields {
        let text = editor.value().to_string();
        match field {
            view::Field::Path => state.path = text,
            view::Field::Source => state.document.text = text,
        }
    }
}

/// Prevent editing keys leaking into movement, chat, inventory or login.
#[allow(clippy::too_many_arguments)]
fn claim_keyboard(
    mut typing: ResMut<crate::keys::Typing>,
    mut focus: ResMut<InputFocus>,
    fields: Query<(&view::Field, &Interaction)>,
    frames: Query<&crate::windows::Frame, With<view::Root>>,
    shown: Res<Shown>,
    state: Res<Workbench>,
    script: Option<Res<Script>>,
    mouse: Res<ButtonInput<MouseButton>>,
) {
    let ours = focus.get().is_some_and(|entity| fields.contains(entity));
    let hidden = !shown.displayed(WindowId::Scripts)
        || state.tab != Tab::Editor
        || frames.iter().any(crate::windows::Frame::minimized);
    // The source editor routes ordered pointer events itself, including a
    // complete click between frames. Bevy may already report Hovered here.
    let source = focus.get().is_some_and(|entity| {
        fields
            .get(entity)
            .is_ok_and(|(field, _)| matches!(field, view::Field::Source))
    });
    let outside = !source
        && mouse.just_pressed(MouseButton::Left)
        && !fields
            .iter()
            .any(|(_, interaction)| *interaction == Interaction::Pressed);
    let usable = focus
        .get()
        .and_then(|entity| fields.get(entity).ok())
        .is_none_or(|(field, _)| keeps_keyboard(field, script.as_deref(), state.busy()));
    if ours && (hidden || outside || !usable) {
        focus.clear();
    }
    typing.set(
        Holder::Script,
        focus.get().is_some_and(|entity| fields.contains(entity)),
    );
    if typing.has(Holder::Script) {
        typing.composing = false;
        typing.set(Holder::Quantity, false);
    }
}

/// Route explicit user actions; loading, saving and opening Help never run code.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn controls(
    mut commands: Commands,
    buttons: crate::clicks::Clicks<view::Action>,
    picks: crate::clicks::Clicks<view::PickLine>,
    mut state: ResMut<Workbench>,
    (status, mut control): (Res<RunStatus>, ResMut<RunControl>),
    script: Option<Res<Script>>,
    settings: Res<crate::ViewerSettings>,
    (online, book_hand): (
        Res<crate::online::OnlineState>,
        Res<crate::spellbook::BookHand>,
    ),
    mut focus: ResMut<InputFocus>,
    (mut bindings, mut carry, profile): (
        ResMut<crate::hud::hotbar::Bindings>,
        ResMut<crate::hud::hotbar::carry::Carry>,
        Res<crate::profile_files::Profile>,
    ),
) {
    // The editor is read-only while a run lasts, so for a run started from
    // it the check describes the source the Execution view shows.
    for view::PickLine(line) in picks.iter() {
        if status.phase() != Phase::Paused {
            continue;
        }
        if !state.describes(&status) {
            state.message = FOREIGN_RUN.into();
            continue;
        }
        let statements = state.document.check().statements.clone();
        match statements.and_then(|statements| breakpoints::statement_at(*line, &statements)) {
            Some(target) => {
                state.run_target = Some(target);
                state.message = format!("Run to cursor goes to line {target}.");
            }
            None => state.message = "No statement on or below that line.".into(),
        }
    }
    for action in buttons.iter() {
        use view::Action;
        match action {
            // During a run the editor shows the run's source read-only;
            // while paused its caret and dots work.
            Action::Tab(tab) => state.tab = *tab,
            Action::ToggleLibrary => state.library_collapsed = !state.library_collapsed,
            Action::Help(page) => {
                state.help_page = *page;
                state.tab = Tab::Help;
            }
            Action::Pause if script.is_some() => control.request(Request::Pause),
            Action::Resume if status.phase() == Phase::Paused => control.request(Request::Resume),
            Action::Step if status.phase() == Phase::Paused => control.request(Request::Step),
            Action::StepInto if status.phase() == Phase::Paused => {
                control.request(Request::StepInto);
            }
            Action::StepOut if status.phase() == Phase::Paused => {
                control.request(Request::StepOut);
            }
            // The editor is read-only while a run lasts, so for a run started
            // from it the caret and check still describe the run's snapshot.
            Action::RunToCursor if status.phase() == Phase::Paused && !state.describes(&status) => {
                state.message = FOREIGN_RUN.into();
            }
            Action::RunToCursor if status.phase() == Phase::Paused => {
                let statements = state.document.check().statements.clone();
                match state
                    .run_target
                    .or(state.caret_line)
                    .zip(statements)
                    .and_then(|(line, statements)| breakpoints::statement_at(line, &statements))
                {
                    Some(line) => {
                        // The run holds the line from here; the pick is used.
                        state.run_target = None;
                        state.message.clear();
                        control.request(Request::RunTo(line));
                    }
                    None => {
                        state.message =
                            "Click a source line above to choose where Run to cursor stops.".into();
                    }
                }
            }
            Action::Stop if script.is_some() => control.request(Request::Stop),
            Action::Hotbutton if script.is_none() && !state.busy() => {
                if profile.key_ref().is_none() {
                    state.message = "Enter a character before making a script hotbutton.".into();
                } else if crate::hud::hotbar::carry::cursor_busy(online.world(), &book_hand) {
                    state.message = "Clear your cursor before making a script hotbutton.".into();
                } else {
                    match state.hotbutton(&mut bindings) {
                        Ok(binding) => {
                            carry.put(binding);
                            focus.clear();
                            state.message = "Click a hotbar slot to place this saved script. Press to start, pause or resume; right-click to stop.".into();
                        }
                        Err(error) => state.message = error,
                    }
                }
            }
            Action::Cancel => {
                state.confirm = None;
                state.message.clear();
            }
            _ if script.is_some() || state.busy() => (),
            Action::Discard => {
                if let Some(action) = state.confirm.take() {
                    state.replace_now(action);
                }
            }
            Action::New => state.replace(Replace::New),
            Action::Open => match state.library.path(&state.path) {
                Ok(path) => state.replace(Replace::Open(path)),
                Err(error) => state.message = error,
            },
            Action::Reload => {
                if let Some(path) = state.document.path.clone() {
                    state.replace(Replace::Open(path));
                } else {
                    state.message = "This document has not been loaded or saved yet.".into();
                }
            }
            Action::Save => state.save(),
            Action::SetLength(length) => {
                state.run_length = *length;
                state.message = match state.run_length {
                    crate::script::RunLength::Default => {
                        "Runs keep the default bounds: 15 minutes, 5,000 statements, 500 actions and loops of 100.".into()
                    }
                    crate::script::RunLength::Unlimited => {
                        "Runs go until they end or you press Stop. Paces, waits and the server's rules still apply.".into()
                    }
                    length @ crate::script::RunLength::Minutes(_) => format!(
                        "Runs may go {} with no count of statements, actions or loops. Paces and waits still apply.",
                        length.span()
                    ),
                };
            }
            Action::Run | Action::RunToCursor => match state.document.program() {
                Ok(program) if program.statement_count() == 0 => {
                    state.message = "Add a statement before running.".into();
                }
                Ok(program) => {
                    // Dots on lines without a statement are kept but not used.
                    let statements = program.statement_lines();
                    let dots = state
                        .document
                        .breakpoints
                        .intersection(&statements)
                        .copied()
                        .collect();
                    let run_to = if matches!(action, Action::RunToCursor) {
                        let Some(line) = state
                            .caret_line
                            .and_then(|line| breakpoints::statement_at(line, &statements))
                        else {
                            state.message = "Place the caret on or above a statement.".into();
                            continue;
                        };
                        Some(line)
                    } else {
                        None
                    };
                    state.run_target = None;
                    let script = Script::for_viewer(program, &settings.0, online.enabled)
                        .run_length(state.run_length)
                        .with_breakpoints(dots, run_to);
                    commands.insert_resource(script.status().clone());
                    commands.insert_resource(RunControl::default());
                    commands.insert_resource(script);
                    focus.clear();
                    state.tab = Tab::Execution;
                    state.message = "Running the current buffer; the file is unchanged.".into();
                }
                Err(error) => state.message = error.to_string(),
            },
            Action::Pause
            | Action::Resume
            | Action::Step
            | Action::StepInto
            | Action::StepOut
            | Action::Stop
            | Action::Hotbutton
            | Action::Length => (),
        }
    }
}

/// Install only this document's result, preserving the buffer on every failure.
fn poll(mut state: ResMut<Workbench>) {
    let generation = state.generation;
    let Some(result) = state.job.poll(Some(generation)) else {
        return;
    };
    match result {
        FileResult::Open(Ok((path, text))) => {
            state.path = state.library.relative(&path);
            let reloaded = state.document.path.as_ref() == Some(&path);
            let previous = std::mem::replace(&mut state.document, Document::loaded(path, text));
            // Reload keeps the dots on their lines; another file starts clean.
            if reloaded {
                state.document.breakpoints = breakpoints::follow(
                    &previous.breakpoints,
                    &previous.text,
                    &state.document.text,
                );
            }
            state.revision = state.revision.wrapping_add(1);
            state.message = "Loaded. Run starts the scenario.".into();
        }
        FileResult::Save(Ok((path, text))) => {
            state.document.saved(path, text);
            state.library.invalidate();
            state.message = "Saved.".into();
        }
        FileResult::Open(Err(error)) | FileResult::Save(Err(error)) => state.message = error,
    }
}

#[cfg(test)]
mod tests;
