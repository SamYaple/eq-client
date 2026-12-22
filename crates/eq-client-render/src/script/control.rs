//! Opt-in local control of the existing executor. No gameplay is implemented here.
mod runbook;

use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use bevy::{input_focus::InputFocus, prelude::*};
use serde_json::{Value, json};

use super::execution::FlowStatus;
use super::{Phase, Program, Request, RunControl, RunStatus, Script};
use crate::background::Background;
use eq_client_script::control::{files, protocol};
use protocol::{Envelope, Operation};

const POLL: Duration = Duration::from_millis(250);
const EXCHANGE_STALL: Duration = Duration::from_secs(2);
const HISTORY: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Receipt {
    id: u64,
    outcome: &'static str,
    code: &'static str,
    run_id: Option<u64>,
    line: Option<usize>,
    message: Option<String>,
}

impl Receipt {
    fn new(id: u64, outcome: &'static str, code: &'static str, run_id: Option<u64>) -> Self {
        Self {
            id,
            outcome,
            code,
            run_id,
            line: None,
            message: None,
        }
    }

    fn rejected(id: u64, code: &'static str) -> Self {
        Self::new(id, "rejected", code, None)
    }

    fn json(&self) -> Value {
        json!({"id":self.id,"outcome":self.outcome,"code":self.code,
            "run_id":self.run_id,"line":self.line,"message":self.message})
    }
}

#[derive(Clone, Debug)]
struct Snapshot {
    id: u64,
    origin: &'static str,
    phase: Phase,
    queued: bool,
    line: Option<usize>,
    completed: usize,
    authored_actions: usize,
    executed_statements: Option<usize>,
    elapsed_ms: u64,
    message: Option<String>,
    expected_world: Option<super::ExpectedWorld>,
    scope_refused: bool,
}

impl Snapshot {
    fn update(&mut self, status: &RunStatus, queued: bool) {
        self.phase = status.phase();
        self.queued = queued && self.phase.active();
        self.line = status.line();
        (self.completed, self.authored_actions) = status.progress();
        self.executed_statements = status.flow().map(FlowStatus::statements);
        self.elapsed_ms = u64::try_from(status.elapsed().as_millis()).unwrap_or(u64::MAX);
        self.message = status
            .events()
            .back()
            .map(|event| protocol::message(&event.message));
        self.expected_world.clone_from(&status.expected_world);
        self.scope_refused = status.scope_refused;
    }

    fn terminal(&self) -> bool {
        !self.phase.active() && self.phase != Phase::Idle
    }

    fn json(&self) -> Value {
        let phase = if self.queued {
            "queued"
        } else {
            phase_name(self.phase)
        };
        let total = self
            .executed_statements
            .is_none()
            .then_some(self.authored_actions);
        let mut result = json!({"id":self.id,"origin":self.origin,"phase":phase,"line":self.line,
            "completed_steps":self.completed,"total_steps":total,
            "elapsed_ms":self.elapsed_ms,"message":self.message});
        result["expected_world"] = world_json(self.expected_world.as_ref());
        result["scope_refused"] = json!(self.scope_refused);
        if let Some(statements) = self.executed_statements {
            result["authored_actions"] = json!(self.authored_actions);
            result["executed_statements"] = json!(statements);
        }
        result
    }
}

fn world_json(world: Option<&super::ExpectedWorld>) -> Value {
    world.map_or(
        Value::Null,
        |world| json!({"admission_id":world.admission_id,"zone":world.zone}),
    )
}

fn phase_name(phase: Phase) -> &'static str {
    match phase {
        Phase::Idle => "idle",
        Phase::Running => "running",
        Phase::WaitingForFocus => "waiting_for_focus",
        Phase::WaitingForInput => "waiting_for_input",
        Phase::WaitingForPointer => "waiting_for_pointer",
        Phase::Pausing => "pausing",
        Phase::Paused => "paused",
        Phase::Following => "following",
        Phase::Completed => "completed",
        Phase::Stopped => "stopped",
        Phase::Failed => "failed",
    }
}

struct Tracked {
    identity: Arc<()>,
    snapshot: Snapshot,
    archived: bool,
}

#[derive(Clone, Copy)]
pub(super) struct CursorSetup {
    pub(super) blocked: Option<&'static str>,
    queued: Option<usize>,
}

impl CursorSetup {
    const fn unknown(code: &'static str) -> Self {
        Self {
            blocked: Some(code),
            queued: None,
        }
    }
}

/// Read only settled local evidence. A missing snapshot is never empty.
pub(super) fn cursor_setup(
    online: &crate::online::OnlineState,
    controller: Option<&crate::inventory::InventoryState>,
) -> CursorSetup {
    let world = online.world();
    if runbook::admission_id(online).is_none() || world.player().is_none() {
        return CursorSetup::unknown("cursor_unavailable");
    }
    let inventory = world.worker_inventory();
    if !inventory.received() || inventory.stale() {
        return CursorSetup::unknown("cursor_inventory_unknown");
    }
    let queued = inventory.queued().count();
    let blocked = if world.inventory_moves_pending()
        || controller.is_none_or(crate::inventory::InventoryState::cursor_unsettled)
    {
        Some("cursor_pending")
    } else if queued > 0 {
        Some("cursor_queued")
    } else if inventory
        .items()
        .contains_key(&eq_client_core::inventory::InventorySlot::CURSOR)
    {
        Some("cursor_item")
    } else {
        match world.known_cursor_coins() {
            None => Some("cursor_coins_unknown"),
            Some(coins) if !coins.is_empty() => Some("cursor_coins"),
            Some(_) => None,
        }
    };
    CursorSetup {
        blocked,
        queued: Some(queued),
    }
}

/// The active local control channel. Its presence enables the Runbook menu entry.
#[derive(Resource)]
pub(crate) struct Bridge {
    root: PathBuf,
    instance: String,
    closed: bool,
    writer: files::Writer,
    // Only a successful close within the deadline can acknowledge publication.
    published: Option<std::sync::mpsc::SyncSender<()>>,
    #[cfg(test)]
    shutdown_done: Option<std::sync::mpsc::Sender<()>>,
    next_poll: Duration,
    revision: u64,
    next_run: u64,
    processed: Option<(Envelope, Receipt)>,
    receipt: Option<Receipt>,
    current: Option<Tracked>,
    runbook: Option<runbook::Run>,
    admission_id: Option<u64>,
    world: Option<super::ExpectedWorld>,
    require_empty_cursor: bool,
    store_cursor_items: bool,
    cursor: CursorSetup,
    export: runbook::export::Export,
    ui_export: runbook::export::Export,
    history: VecDeque<Snapshot>,
    protocol_error: Option<String>,
    io_error: Option<String>,
    last_exchange: Option<Instant>,
    job: Background<Result<Option<Vec<u8>>, String>>,
}

impl Bridge {
    pub(super) fn mark(
        &mut self,
        id: u64,
        item: &str,
        online: &crate::online::OnlineState,
    ) -> Result<(), &'static str> {
        self.runbook.as_mut().ok_or("no active Runbook")?.mark(
            id,
            item,
            runbook::admission_id(online),
        )
    }

    /// An idle controller with the same receiver, without filesystem polling/UI.
    #[cfg(test)]
    pub(crate) fn install_idle_test_receiver(app: &mut App) {
        app.insert_resource(Self::new("synthetic-control".into(), "idle-test".into()))
            .init_resource::<RunStatus>()
            .init_resource::<RunControl>()
            .add_systems(PreUpdate, (receive, observe).chain());
    }

    fn new(root: PathBuf, instance: String) -> Self {
        let writer = files::Writer::new(&root);
        Self {
            root,
            instance,
            closed: false,
            writer,
            published: None,
            #[cfg(test)]
            shutdown_done: None,
            next_poll: Duration::ZERO,
            revision: 0,
            next_run: 0,
            processed: None,
            receipt: None,
            current: None,
            runbook: None,
            admission_id: None,
            world: None,
            require_empty_cursor: false,
            store_cursor_items: false,
            cursor: CursorSetup::unknown("cursor_unavailable"),
            export: runbook::export::Export::default(),
            ui_export: runbook::export::Export::default(),
            history: VecDeque::new(),
            protocol_error: None,
            io_error: None,
            last_exchange: None,
            job: Background::default(),
        }
    }

    fn archive(&mut self) {
        let Some(current) = &mut self.current else {
            return;
        };
        if current.archived || !current.snapshot.terminal() {
            return;
        }
        if self.history.len() == HISTORY {
            self.history.pop_front();
        }
        self.history.push_back(current.snapshot.clone());
        current.archived = true;
    }

    fn bind(&mut self, status: &RunStatus, origin: &'static str) -> Option<u64> {
        let id = self.next_run.checked_add(1)?;
        if let Some(current) = &mut self.current
            && !current.snapshot.terminal()
        {
            current.snapshot.phase = Phase::Failed;
            current.snapshot.queued = false;
            current.snapshot.message =
                Some("Executor replaced before its terminal outcome was observed".into());
        }
        self.archive();
        self.next_run = id;
        let mut snapshot = Snapshot {
            id,
            origin,
            phase: Phase::Idle,
            queued: false,
            line: None,
            completed: 0,
            authored_actions: 0,
            executed_statements: None,
            elapsed_ms: 0,
            message: None,
            expected_world: None,
            scope_refused: false,
        };
        snapshot.update(status, true);
        self.current = Some(Tracked {
            identity: status.identity.clone(),
            snapshot,
            archived: false,
        });
        Some(id)
    }

    fn observe(&mut self, status: &RunStatus, queued: bool) {
        if status.phase() == Phase::Idle {
            return;
        }
        if !self
            .current
            .as_ref()
            .is_some_and(|run| Arc::ptr_eq(&run.identity, &status.identity))
            && self.bind(status, "other").is_none()
        {
            self.protocol_error =
                Some("Run identifiers exhausted; control cannot name another run".into());
            return;
        }
        if let Some(current) = &mut self.current {
            current.snapshot.update(status, queued);
        }
        self.archive();
    }

    /// A consumed id can never dispatch again, even after its earlier run ends.
    fn fresh(&mut self, request: &Envelope) -> bool {
        self.protocol_error = None;
        let rejected = if request.instance != self.instance {
            Some(Receipt::rejected(request.id, "wrong_instance"))
        } else if let Some((previous, receipt)) = &self.processed {
            match request.id.cmp(&previous.id) {
                std::cmp::Ordering::Equal => Some(if request == previous {
                    receipt.clone()
                } else {
                    Receipt::rejected(request.id, "id_conflict")
                }),
                std::cmp::Ordering::Less => Some(Receipt::rejected(request.id, "stale_id")),
                std::cmp::Ordering::Greater => None,
            }
        } else {
            None
        };
        if let Some(receipt) = rejected {
            self.receipt = Some(receipt);
            false
        } else {
            true
        }
    }

    fn finish_request(&mut self, request: Envelope, receipt: Receipt) {
        self.receipt = Some(receipt.clone());
        self.processed = Some((request, receipt));
    }

    fn export_runbook(
        &mut self,
        runbook_id: u64,
        target: files::RunbookExport,
        admission_id: Option<u64>,
    ) -> Result<(), &'static str> {
        let run = self
            .runbook
            .as_ref()
            .filter(|run| run.id == runbook_id)
            .ok_or("runbook_changed")?;
        let export = match target {
            files::RunbookExport::Harness(_) => &mut self.export,
            files::RunbookExport::Window => &mut self.ui_export,
        };
        export.queue(
            self.writer.clone(),
            run,
            target,
            &self.instance,
            admission_id,
        )
    }

    fn channel_health(&self) -> &'static str {
        if self.closed {
            "closed"
        } else if self.io_error.is_some() {
            "io_error"
        } else if self
            .last_exchange
            .is_some_and(|last| last.elapsed() >= EXCHANGE_STALL)
        {
            "stalled"
        } else if self.protocol_error.is_some() {
            "request_error"
        } else if self.last_exchange.is_some() {
            "ready"
        } else {
            "waiting"
        }
    }

    fn snapshot(&self) -> Vec<u8> {
        serde_json::to_vec(&json!({"version":protocol::VERSION,"instance":self.instance,
            "client_state":if self.closed { "closed" } else { "open" },
            "revision":self.revision,"last_processed_id":self.processed.as_ref().map_or(0, |(request, _)| request.id),
            "last_request":self.receipt.as_ref().map(Receipt::json),
            "run":self.current.as_ref().map(|run| run.snapshot.json()),
            "admission_id":self.admission_id,"control_health":self.channel_health(),
            "world":world_json(self.world.as_ref()),
            "cursor_setup":{
                "state":self.cursor.blocked.unwrap_or("empty"),
                "queued":self.cursor.queued,
                "required_by_default":self.require_empty_cursor,
                "store_items":self.store_cursor_items
            },
            "runbook":self.runbook.as_ref().map(runbook::Run::json),
            "runbook_export":self.export.json(self.closed),
            "runbook_ui_export":self.ui_export.json(self.closed),
            "recent_runs":self.history.iter().map(Snapshot::json).collect::<Vec<_>>(),
            "protocol_error":self.protocol_error,"io_error":self.io_error})).expect("bounded control values serialize")
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        if self.revision == 0 && self.published.is_none() {
            return;
        }
        self.closed = true;
        self.admission_id = None;
        self.world = None;
        self.export.poll();
        self.ui_export.poll();
        self.revision = self.revision.saturating_add(1);
        if let Some(current) = &mut self.current
            && !current.snapshot.terminal()
        {
            current.snapshot.phase = Phase::Failed;
            current.snapshot.queued = false;
            current.snapshot.message = Some("Client closed before run completed".into());
        }
        self.archive();
        #[cfg(test)]
        let done = self.shutdown_done.take();
        let off_frame = |work: Box<dyn FnOnce() + Send>| {
            bevy::tasks::AsyncComputeTaskPool::get_or_init(bevy::tasks::TaskPool::new)
                .spawn(async move {
                    work();
                    #[cfg(test)]
                    if let Some(done) = done {
                        let _ = done.send(());
                    }
                })
                .detach();
        };
        if let Err(error) = self
            .writer
            .finish(self.snapshot(), Duration::from_secs(1), off_frame)
        {
            warn!(%error, "Script control shutdown status unavailable");
        } else if let Some(published) = self.published.take() {
            let _ = published.try_send(());
        }
    }
}

/// Install the receiver and its checklist together after creating the inbox.
pub(crate) fn install(app: &mut App) -> std::io::Result<Option<std::sync::mpsc::Receiver<()>>> {
    let Some(root) = app
        .world()
        .resource::<crate::ViewerSettings>()
        .0
        .script_control
        .clone()
    else {
        return Ok(None);
    };
    files::prepare(&root)?;
    let instance = format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    );
    let (published, receipt) = std::sync::mpsc::sync_channel(1);
    let mut bridge = Bridge::new(root, instance);
    let flag = std::env::var_os("EQ_TEST_EMPTY_CURSOR");
    bridge.store_cursor_items = flag.as_deref().is_some_and(|v| v == "store");
    bridge.require_empty_cursor =
        bridge.store_cursor_items || flag.as_deref().is_some_and(|v| v == "1");
    bridge.published = Some(published);
    app.insert_resource(bridge)
        .add_systems(
            PreUpdate,
            receive
                .after(bevy::input::InputSystems)
                .before(super::drive),
        )
        .add_systems(PreUpdate, observe.after(super::drive))
        .add_systems(Last, publish);
    runbook::view::install(app);
    Ok(Some(receipt))
}

fn observe(script: Option<Res<Script>>, status: Res<RunStatus>, mut bridge: ResMut<Bridge>) {
    observe_run(&mut bridge, script.as_deref(), &status);
}

fn observe_run(bridge: &mut Bridge, script: Option<&Script>, status: &RunStatus) {
    match script {
        Some(script) => bridge.observe(script.status(), script.started.is_none()),
        None => bridge.observe(status, false),
    }
}

#[allow(clippy::too_many_arguments)]
fn receive(
    mut commands: Commands,
    mut bridge: ResMut<Bridge>,
    script: Option<Res<Script>>,
    status: Res<RunStatus>,
    (settings, online, inventory): (
        Res<crate::ViewerSettings>,
        Res<crate::online::OnlineState>,
        Option<Res<crate::inventory::InventoryState>>,
    ),
    mut control: ResMut<RunControl>,
    mut focus: Option<ResMut<InputFocus>>,
    real: crate::real_clock::RealClock,
) {
    observe_run(&mut bridge, script.as_deref(), &status);
    let admission_id = runbook::admission_id(&online);
    bridge.admission_id = admission_id;
    bridge.world = super::scope::current(&online);
    bridge.cursor = cursor_setup(&online, inventory.as_deref());
    bridge.export.poll();
    bridge.ui_export.poll();
    let Some(result) = bridge.job.poll(Some(0)) else {
        return;
    };
    let bytes = match result {
        Ok(bytes) => {
            bridge.io_error = None;
            bridge.last_exchange = Some(real.now());
            bytes
        }
        Err(error) => {
            if bridge.io_error.as_ref() != Some(&error) {
                warn!(%error, "Script control I/O failed");
            }
            bridge.io_error = Some(protocol::message(&error));
            return;
        }
    };
    let Some(bytes) = bytes else { return };
    let request = match protocol::parse(&bytes) {
        Ok(request) => request,
        Err(error) => {
            bridge.protocol_error = Some(error.into());
            return;
        }
    };
    if !bridge.fresh(&request) {
        return;
    }
    let require_empty = request
        .require_empty_cursor
        .unwrap_or(bridge.require_empty_cursor);
    let receipt = match &request.operation {
        Operation::Start(_) if script.is_some() => Receipt::rejected(request.id, "busy"),
        Operation::Start(source) => start_request(
            &mut bridge,
            (
                request.id,
                source,
                request.expected_world.as_ref(),
                require_empty,
            ),
            (&settings.0, &online),
            &mut commands,
            focus.as_deref_mut(),
        ),
        Operation::Stop(id) => {
            stop_request(&bridge, request.id, *id, script.as_deref(), &mut control)
        }
        Operation::Status => Receipt::new(
            request.id,
            "observed",
            "status",
            bridge.current.as_ref().map(|run| run.snapshot.id),
        ),
        Operation::RunbookStart(definition) => {
            bridge.runbook = Some(runbook::Run::new(request.id, definition.clone()));
            Receipt::new(request.id, "accepted", "runbook_started", None)
        }
        Operation::RunbookResult(update) => match bridge
            .runbook
            .as_mut()
            .ok_or("runbook_changed")
            .and_then(|run| run.record(request.id, update, admission_id))
        {
            Ok(()) => Receipt::new(request.id, "accepted", "runbook_result_recorded", None),
            Err(code) => Receipt::rejected(request.id, code),
        },
        Operation::RunbookExport(id) => {
            match bridge.export_runbook(
                *id,
                files::RunbookExport::Harness(request.id),
                admission_id,
            ) {
                Ok(()) => Receipt::new(request.id, "accepted", "runbook_export_queued", None),
                Err(code) => Receipt::rejected(request.id, code),
            }
        }
    };
    bridge.finish_request(request, receipt);
}

fn start_request(
    bridge: &mut Bridge,
    (request_id, source, expected_world, require_empty): (
        u64,
        &str,
        Option<&super::ExpectedWorld>,
        bool,
    ),
    (settings, online): (&crate::ViewerConfig, &crate::online::OnlineState),
    commands: &mut Commands,
    focus: Option<&mut InputFocus>,
) -> Receipt {
    let mut storage = None;
    if require_empty && let Some(reason) = bridge.cursor.blocked {
        if !bridge.store_cursor_items || !matches!(reason, "cursor_item" | "cursor_queued") {
            return Receipt::rejected(request_id, reason);
        }
        let Some(admission) = bridge.admission_id else {
            return Receipt::rejected(request_id, "cursor_unavailable");
        };
        storage = Some(super::cursor_storage::Storage::new(admission, online));
    }
    let program = match prepare(source, &bridge.root) {
        Ok(program) => program,
        Err(error) => {
            let mut receipt = Receipt::rejected(request_id, "invalid_program");
            receipt.line = error.line;
            receipt.message = Some(protocol::message(&error.message));
            return receipt;
        }
    };
    let mut script = Script::for_viewer(program, settings, online.enabled);
    // A program containing only function definitions has source statements
    // but no top-level work. It would finish before storage could run.
    if storage.is_some() && script.exhausted() {
        let mut receipt = Receipt::rejected(request_id, "invalid_program");
        receipt.message = Some("Add a top-level statement before storing cursor items".into());
        return receipt;
    }
    script.cursor_storage = storage;
    script.progress.expected_world = expected_world.cloned();
    if require_empty {
        script.cursor_start = bridge.admission_id;
    }
    let Some(id) = bridge.bind(script.status(), "control") else {
        return Receipt::rejected(request_id, "run_ids_exhausted");
    };
    commands.insert_resource(script.status().clone());
    commands.insert_resource(RunControl::default());
    commands.insert_resource(script);
    if let Some(focus) = focus {
        focus.clear();
    }
    Receipt::new(request_id, "accepted", "start_queued", Some(id))
}

fn stop_request(
    bridge: &Bridge,
    request_id: u64,
    run_id: u64,
    script: Option<&Script>,
    control: &mut RunControl,
) -> Receipt {
    if bridge
        .current
        .as_ref()
        .is_none_or(|run| run.snapshot.id != run_id)
    {
        Receipt::rejected(request_id, "run_changed")
    } else if !script.is_some_and(|script| script.status().phase().active()) {
        Receipt::rejected(request_id, "not_running")
    } else {
        control.request(Request::Stop);
        Receipt::new(request_id, "stop_requested", "stop_requested", Some(run_id))
    }
}

fn prepare(source: &str, base: &std::path::Path) -> Result<Program, super::ParseError> {
    let program = Program::parse(source, base)?;
    if program.statement_count() == 0 {
        return Err(super::ParseError {
            line: None,
            span: None,
            message: "Add a statement before running".into(),
        });
    }
    Ok(program)
}

fn publish(
    time: Res<Time<Real>>,
    script: Option<Res<Script>>,
    status: Res<RunStatus>,
    online: Res<crate::online::OnlineState>,
    inventory: Option<Res<crate::inventory::InventoryState>>,
    mut bridge: ResMut<Bridge>,
) {
    observe_run(&mut bridge, script.as_deref(), &status);
    bridge.admission_id = runbook::admission_id(&online);
    bridge.world = super::scope::current(&online);
    bridge.cursor = cursor_setup(&online, inventory.as_deref());
    if bridge.job.pending(Some(0)) || time.elapsed() < bridge.next_poll {
        return;
    }
    bridge.next_poll = time.elapsed() + POLL;
    bridge.revision = bridge.revision.saturating_add(1);
    let bytes = bridge.snapshot();
    let writer = bridge.writer.clone();
    bridge.job.start(0, move || writer.exchange(&bytes));
}

#[cfg(test)]
mod tests;
