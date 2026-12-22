//! The sessions the graphical client runs, each on its own thread: what one
//! logs in with, and the thread's ownership.
mod effect_trace;
mod freshness;
mod machine;
mod relay;

use anyhow::Result;
use eq_client_assets::spells::Definitions;
use eq_client_core::{
    WorldEvent, WorldUpdate, food::AutoEat, machine::DisplaySnapshot, world::Link,
};
use eq_network::client::{
    CancellationToken, Client, ClientConfig, ClientEvent, ClientIdentity, ConnectionState,
    InstalledZoneBoundaries, RecordEvent, RunError, RunOptions, ServerProtocol,
};
use std::{
    env,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::Duration,
};
use zeroize::Zeroizing;

/// Chat lines keep their text; string-table messages are resolved by presentation.
fn chat_update(event: eq_network::chat::ChatEvent) -> Option<WorldUpdate> {
    use eq_client_core::chat::Spoken;
    let spoken =
        eq_client_core::chat::spoken(event.speak_mode, event.language, event.sender.as_deref());
    // An NPC's special say, shout or emote reads as the server's own
    // formatted NPC line of that kind, so the chat and the log word it alike.
    if let (Some(Spoken::String(string_id)), Some(speaker), Some(message)) =
        (spoken, &event.sender, &event.message)
    {
        return Some(WorldUpdate::ServerMessage {
            string_id,
            arguments: vec![speaker.clone().into(), message.clone().into()],
            message_type: event.message_type,
        });
    }
    if let Some(string_id) = event.string_id {
        return Some(WorldUpdate::ServerMessage {
            string_id,
            arguments: event
                .arguments
                .unwrap_or_default()
                .into_iter()
                .map(Into::into)
                .collect(),
            message_type: event.message_type,
        });
    }
    event
        .message
        .filter(|message| !message.text.is_empty())
        .map(|message| {
            WorldUpdate::Chat(eq_client_core::chat::ChatLine {
                // A special word to the group reads as a group line.
                channel: match spoken {
                    Some(Spoken::Channel(channel)) => channel,
                    _ => event.channel_name,
                },
                sender: event.sender,
                target: event.target,
                message,
                source: eq_client_core::chat::Source::Server,
                message_type: event.message_type,
                // A player's channel message carries its tongue; the tag is
                // settled as the chat hears it (`tongues::hear`).
                tongue: event.channel.and_then(|channel| {
                    let (language, skill) = event.language.zip(event.language_skill)?;
                    Some(eq_client_core::tongues::Heard {
                        language,
                        skill,
                        channel,
                        named: false,
                    })
                }),
            })
        })
}

/// What a session logs in with.
pub struct Login {
    /// The server type.
    pub protocol: ServerProtocol,
    /// The login server's address.
    pub host: String,
    /// The login server's port.
    pub port: u16,
    /// The account's name.
    pub account: String,
    /// The password, wiped once the session's configuration holds it.
    pub password: Zeroizing<String>,
    /// The world to play on; empty lists the login server's worlds.
    pub server: String,
    /// The character to enter; empty lists the world's characters.
    pub character: String,
}

/// Stable across sessions and password changes; never includes credentials.
fn location_scope(login: &Login) -> Option<String> {
    serde_json::to_string(&(
        format!("{:?}", login.protocol),
        &login.host,
        login.port,
        &login.account,
    ))
    .ok()
}

/// What every session of a run shares.
#[derive(Clone)]
pub struct SessionOptions {
    /// The installation, whose files a Titanium session's login checks.
    pub install: PathBuf,
    /// The layout of the zone on screen, which the session's zone lines follow.
    pub zone_layout: eq_client_assets::LayoutInForce,
    /// This client's settings directory, where it keeps what it must
    /// remember between runs, such as its last machine report's date.
    pub settings: Option<PathBuf>,
    /// The window's display, for the machine's weekly report.
    pub display: DisplaySnapshot,
    /// Ends each session after this many seconds, its login included.
    pub seconds: Option<u64>,
    /// Refuses servers outside this machine's network (a scripted test run).
    pub local_only: bool,
    /// What the session eats and drinks on its own.
    pub auto_eat: AutoEat,
}

/// Owns a session's thread: dropping it cancels the session and waits for
/// the thread to end.
pub struct SessionWorker {
    cancel: CancellationToken,
    worker: Option<JoinHandle<()>>,
    /// Why the session ended, once it has, in the player's words.
    reason: Arc<Mutex<Option<String>>>,
    /// Whether the thread closed its updates itself as it ended.
    closed: Arc<AtomicBool>,
    /// Latest exact observation, bound to this worker rather than its FIFO.
    receive_clock: freshness::ReceiveBridge,
    /// Ends the zone session's wait for a packet, so it takes the requests
    /// queued for it at once.
    wake: eq_network::client::Wake,
}

impl SessionWorker {
    /// Starts a session on its own thread. The configuration is checked
    /// here; the login assets are scanned, and the login made, on the thread,
    /// so starting never holds up the window.
    ///
    /// # Errors
    /// Fails when the login's details cannot make a session, such as an
    /// account too long for the server type.
    #[allow(clippy::too_many_lines)] // Keep startup, event forwarding and shutdown together.
    pub fn start(
        login: Login,
        options: &SessionOptions,
        spell_definitions: Arc<Definitions>,
    ) -> Result<eq_client_render::Session> {
        let protocol = login.protocol;
        let login_began = std::time::Instant::now();
        tracing::debug!("Login submit dispatched");
        let location_scope = location_scope(&login);
        // The window wakes the session at the end of each frame, so a zone
        // takes the frame's requests then and not at its next packet.
        let wake = eq_network::client::Wake::new();
        let receive_clock = freshness::ReceiveBridge::default();
        let client = client(login, options)?
            .with_wake(wake.clone())
            .with_transport_freshness(receive_clock.observer());
        let classic_npc_consider = client.consider_npcs_by_level();
        let chat_link_expansion = client.titanium_chat_link_expansion();
        let inventory_move_rules = client.inventory_move_rules();
        let spell_provider =
            eq_client_core::spell_tables::Binding::new(client.spell_table_policy());
        let install = options.install.clone();
        let settings = options.settings.clone();
        let cancel = CancellationToken::default();
        let worker_cancel = cancel.clone();
        // The limit covers the whole session: login, character select and every zone.
        if let Some(seconds) = options.seconds {
            let deadline = cancel.clone();
            thread::spawn(move || {
                thread::sleep(Duration::from_secs(seconds));
                deadline.cancel();
            });
        }
        let reason = Arc::new(Mutex::new(None));
        let ended = reason.clone();
        let closed = Arc::new(AtomicBool::new(false));
        let closing = closed.clone();
        let worker_clock = receive_clock.clone();
        let (sender, receiver) = relay::start();
        let (commands, command_queue) = mpsc::sync_channel(32);
        let worker = thread::spawn(move || {
            let _receive_clock_exit = worker_clock.on_exit();
            tracing::debug!(
                elapsed_ms = login_began.elapsed().as_millis(),
                "Login worker started"
            );
            let mut spell_bridge = SpellBridge::new(spell_provider);
            let mut options = RunOptions::default();
            options.reconnect = false;
            let result = {
                // A Titanium login sends what the installation's files hold.
                let sight = crate::logins::speaks_titanium(protocol).then(|| {
                    Arc::new(eq_client_render::SightProvider::from_definitions(
                        spell_provider,
                        spell_definitions,
                    ))
                });
                let client = if let Some(sight) = &sight {
                    client
                        .with_installed_assets(install, settings.as_deref())
                        .with_sight_catalog(sight.clone())
                } else {
                    client
                };
                crate::gaps::begin(settings.as_deref());
                client.run_with_commands(&worker_cancel, options, &command_queue, |event| {
                    // Every event shows the crash watchdog this thread is alive.
                    eq_client_crash::network_alive();
                    if matches!(
                        &event,
                        ClientEvent::World(WorldEvent::ServerSelection { .. })
                    ) {
                        tracing::debug!(
                            elapsed_ms = login_began.elapsed().as_millis(),
                            "Login server list received"
                        );
                    }
                    crate::gaps::write_when_due();
                    if let Some(fact) = spell_bridge.capture(&event)? {
                        if let Some(sight) = &sight {
                            sight.receive(&fact);
                        }
                        sender.send(&worker_cancel, WorldUpdate::SpellTable(fact))?;
                    }
                    let update = match event {
                        ClientEvent::FilesChecking(progress) => {
                            if let Some(progress) = progress {
                                tracing::debug!(
                                    completed = progress.completed,
                                    total = progress.total,
                                    bytes = progress.bytes,
                                    elapsed_ms = progress.elapsed_ms,
                                    cache_hits = progress.cache_hits,
                                    "Client file check progress"
                                );
                            }
                            Some(WorldUpdate::CheckingFiles(progress.map(|progress| {
                                (progress.completed, progress.total, progress.bytes)
                            })))
                        }
                        // A spell table is taken above.
                        ClientEvent::World(WorldEvent::SpellTable(_)) => None,
                        ClientEvent::World(event) => {
                            effect_trace::decoded(protocol, &event);
                            observe_world(&event, settings.as_deref());
                            Some(WorldUpdate::Game(event))
                        }
                        ClientEvent::MovementPacketSnapshot {
                            session_id,
                            request_id,
                            run_id,
                            sent,
                            observed,
                            unix_timestamp_ms,
                        } => Some(WorldUpdate::MovementPacketSnapshot(
                            eq_client_core::MovementPacketSnapshot {
                                session_id,
                                request_id,
                                run_id,
                                sent,
                                observed,
                                unix_timestamp_ms,
                            },
                        )),
                        ClientEvent::Status(status) => {
                            if matches!(
                                status.state,
                                ConnectionState::Disconnected | ConnectionState::Stopped
                            ) {
                                eq_client_crash::network_in_zone(false);
                            }
                            // The round trip times, for `/netstats`.
                            if let Some(ping) = status.ping {
                                let ping = eq_client_core::PingTimes {
                                    master: ping.master,
                                    average: ping.average,
                                    low: ping.low,
                                    high: ping.high,
                                    last: ping.last,
                                    reliable_average: ping.reliable_average,
                                };
                                sender.send(&worker_cancel, WorldUpdate::PingTimes(ping))?;
                            }
                            status_update(status.state)
                        }
                        ClientEvent::Progress(stage) => {
                            eq_client_crash::network_in_zone(in_zone(stage));
                            Some(progress_update(stage))
                        }
                        ClientEvent::Record(record) => match record.event {
                            RecordEvent::Chat(event) => chat_update(event),
                            // A line that couldn't be read comes as a gap
                            // too, which is what counts it.
                            _ => None,
                        },
                        // What the session dropped or could not read goes to
                        // the session's gap file.
                        ClientEvent::Gap(gap) => {
                            effect_trace::gap(&gap);
                            crate::gaps::record(&*gap);
                            None
                        }
                        ClientEvent::Diagnostic(message) => {
                            tracing::info!("{message}");
                            None
                        }
                        // A reconnect is a fresh login; this viewer asks for
                        // none, but says so if one comes.
                        ClientEvent::Reconnecting {
                            error,
                            delay_seconds,
                            ..
                        } => {
                            tracing::warn!("Reconnecting in {delay_seconds} s: {error}");
                            Some(WorldUpdate::Connection(Link::LoggingIn))
                        }
                        // A command from the ended session, dropped unread
                        // before the fresh login; its kind alone is logged.
                        ClientEvent::CommandDropped { command, reason } => {
                            tracing::info!("Dropped {command}: {reason}");
                            None
                        }
                    };
                    if let Some(update) = update {
                        sender.send(&worker_cancel, update)?;
                    }
                    Ok(())
                })
            };
            // Retire before terminal delivery; the guard also covers unwinding.
            worker_clock.retire();
            crate::gaps::end();
            eq_client_crash::network_in_zone(false);
            if let Err(error) = result {
                tracing::error!("Session ended: {error:#}");
                // A session asked to stop ends without a reason to show.
                if !worker_cancel.is_cancelled() {
                    *eq_client_core::locks::lock(&ended) = Some(player_words(&error));
                }
                end_updates(sender, &closing);
            } else {
                closing.store(true, Ordering::Release);
            }
        });
        Ok(eq_client_render::Session {
            location_scope,
            classic_npc_consider,
            chat_link_expansion,
            inventory_move_rules,
            spell_provider,
            updates: receiver,
            commands,
            worker: Box::new(Self {
                cancel,
                worker: Some(worker),
                reason,
                closed,
                receive_clock,
                wake,
            }),
        })
    }
}

/// Captures provider identity and start ordering in the actual producer,
/// before queueing. No renderer drain can relabel these as a newer provider.
struct SpellBridge {
    binding: eq_client_core::spell_tables::Binding,
    run_id: Option<u64>,
    attempt: u64,
}

impl SpellBridge {
    const fn new(binding: eq_client_core::spell_tables::Binding) -> Self {
        Self {
            binding,
            run_id: None,
            attempt: 0,
        }
    }

    fn capture(
        &mut self,
        event: &ClientEvent,
    ) -> Result<Option<eq_client_core::spell_tables::Envelope>> {
        use eq_client_core::spell_tables::Fact;
        use eq_network::client::ConnectionStage;
        if !self.binding.policy().requires_server_tables() {
            return Ok(None);
        }
        let fact = match event {
            ClientEvent::Status(status) if status.state == ConnectionState::Connecting => {
                // Events.reset creates this ID immediately before the actual
                // login attempt. World/zone handoffs do not call that reset.
                self.attempt = self
                    .attempt
                    .checked_add(1)
                    .ok_or_else(|| anyhow::anyhow!("spell provider attempt sequence exhausted"))?;
                self.run_id = status.run_id;
                match status.run_id {
                    Some(run_id) => Fact::RunStarted {
                        run_id,
                        attempt: self.attempt,
                    },
                    None => Fact::RunUnavailable {
                        attempt: self.attempt,
                    },
                }
            }
            ClientEvent::Progress(ConnectionStage::ConnectingZone) => {
                let Some(run_id) = self.run_id else {
                    return Ok(None);
                };
                Fact::ZonePending { run_id }
            }
            ClientEvent::World(WorldEvent::Entered { session_id, .. }) => {
                let Some(run_id) = self.run_id else {
                    return Ok(None);
                };
                Fact::ZoneEntered {
                    run_id,
                    session_id: *session_id,
                }
            }
            ClientEvent::World(WorldEvent::SpellTable(event)) => Fact::Table(event.clone()),
            _ => return Ok(None),
        };
        Ok(Some(self.binding.envelope(fact)))
    }
}

impl eq_client_render::Worker for SessionWorker {
    fn stop(&self) {
        self.receive_clock.retire();
        self.cancel.cancel();
    }

    fn finished(&self) -> bool {
        self.worker.as_ref().is_none_or(JoinHandle::is_finished)
    }

    fn reason(&self) -> Option<String> {
        eq_client_core::locks::lock(&self.reason).clone()
    }

    fn closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    fn transport_freshness(&self) -> Option<eq_client_core::TransportFreshness> {
        let latest = self.receive_clock.latest();
        // Check after the read so a finished/cancelled producer cannot leave
        // its last active value looking live behind ordered teardown news.
        if self.cancel.is_cancelled() || self.finished() || self.closed() {
            self.receive_clock.retire();
            None
        } else {
            latest
        }
    }

    fn wake(&self) {
        self.wake.wake();
    }
}

/// Player-facing reason for returning to login. The worker logs the full
/// error separately.
fn player_words(error: &RunError) -> String {
    match error {
        RunError::Login(refusal) => refusal.to_string(),
        RunError::PlayerAdmission(admission) => {
            format!("{admission}. Log in again to retry entering the character.")
        }
        RunError::Terminated(_) => "Disconnected from the server".to_owned(),
        _ => format!("The session ended: {error}"),
    }
}

/// Ready is connected; treating it as a disconnect would discard admission data.
fn progress_update(stage: eq_network::client::ConnectionStage) -> WorldUpdate {
    use eq_network::client::ConnectionStage;
    WorldUpdate::Connection(match stage {
        ConnectionStage::Ready => Link::Connected,
        ConnectionStage::ConnectingZone
        | ConnectionStage::LoadingCharacter
        | ConnectionStage::EnteringWorld
        | ConnectionStage::Recording => Link::Entering,
        // The login and world servers, and the stages a later protocol adds
        // before the zone.
        _ => Link::LoggingIn,
    })
}

/// Whether a stage is a zone session's, which reports at least every 30
/// seconds and so is watched by the crash watchdog. Before the zone, the
/// session can wait on the player for as long as they like.
fn in_zone(stage: eq_network::client::ConnectionStage) -> bool {
    use eq_network::client::ConnectionStage;
    matches!(
        stage,
        ConnectionStage::ConnectingZone
            | ConnectionStage::LoadingCharacter
            | ConnectionStage::EnteringWorld
            | ConnectionStage::Ready
            | ConnectionStage::Recording
    )
}

/// The worker sends the terminal update for an error after storing the reason.
/// The network reports Disconnected before returning that error.
fn status_update(state: ConnectionState) -> Option<WorldUpdate> {
    Some(WorldUpdate::Connection(match state {
        ConnectionState::Connected => Link::Connected,
        ConnectionState::Zoning => Link::Zoning,
        ConnectionState::Disconnected => return None,
        ConnectionState::Stopped => Link::Ended,
        _ => Link::LoggingIn,
    }))
}

/// The session's client, configured from the login: the login server, the
/// account, and the world and character it goes straight to where named.
fn client(login: Login, options: &SessionOptions) -> Result<Client> {
    let mut config = ClientConfig::for_protocol(
        login.protocol,
        login.account,
        login.password.as_str(),
        login.server,
        login.character,
    );
    config.host = login.host;
    config.port = login.port;
    config.local_only = options.local_only;
    config.auto_eat = options.auto_eat;
    if !config.character.is_empty() {
        let installed = crate::logins::installed_client(login.protocol);
        let native = installed.settings(&options.install).options().player_trade;
        config.initial_player_trade = Some(Arc::new(SavedPlayerTrade {
            directory: options.settings.clone(),
            native,
        }));
    }
    // Which servers resolve same-zone pads from installed boundaries is the
    // networking layer's decision; the client only offers the installed data.
    config.installed_zone_boundaries = Some(Arc::new(InstalledRegions {
        install: options.install.clone(),
        layout: options.zone_layout.clone(),
    }));
    // The `EQMac` program keeps its language minimum levels in itself; the
    // session trains languages on the Mac-era servers only with them
    // (6.597), so they are read from the installed program, shape-checked.
    let mac = crate::generations::dialect(eq_client_core::GameDialect::from(login.protocol))
        .installed_language_levels;
    if mac {
        config.installed_language_levels =
            eq_client_assets::program::installed_language_levels(&options.install)
                .and_then(eq_client_core::training::LanguageLevels::checked);
    }
    // A Titanium client entering a watched world tells it what machine the
    // player entered it on, once a week: this machine's own account, made
    // when it is due and dated by the last one this client or the installed
    // client remembers. Which worlds hear it is the server type's to say
    // (`sends_system_info`).
    if crate::logins::speaks_titanium(login.protocol) {
        config.sysinfo = Some(Arc::new(machine::HostMachine::new(
            crate::logins::installed_client(login.protocol),
            options.install.clone(),
            options.settings.clone(),
            options.display.clone(),
        )));
    }
    let hostname = env::var("COMPUTERNAME").or_else(|_| env::var("HOSTNAME"));
    let username = env::var("USERNAME").or_else(|_| env::var("USER"));
    Client::new(
        config,
        ClientIdentity::new(
            identity_field(hostname.ok(), "EQCLIENT"),
            identity_field(username.ok(), "PLAYER"),
        ),
    )
}

/// The configured character enters without the interactive list, which
/// normally supplies its saved incoming trade policy.
#[derive(Debug)]
struct SavedPlayerTrade {
    directory: Option<PathBuf>,
    native: Option<u8>,
}

impl eq_network::client::InitialPlayerTrade for SavedPlayerTrade {
    fn policy(
        &self,
        world: Option<&str>,
        character: &str,
    ) -> eq_client_core::exchange::PlayerTrade {
        eq_client_render::initial_player_trade(
            self.directory.as_ref(),
            self.native,
            world,
            character,
        )
    }
}

/// Uses the same installed terrain archive as the scene for the admitted
/// zone. The session asks only when a boundary resolved within that zone.
#[derive(Debug)]
struct InstalledRegions {
    install: PathBuf,
    layout: eq_client_assets::LayoutInForce,
}

impl InstalledZoneBoundaries for InstalledRegions {
    fn underworld_stand(
        &self,
        player: &eq_client_core::PlayerState,
        classic_reduced: bool,
    ) -> Option<f32> {
        let scale = eq_client_assets::scale::TITANIUM.drawn_scale(
            player.race,
            player.gender,
            player.size,
            eq_client_assets::scale::ZoneScale { classic_reduced },
        );
        Some(eq_client_core::drawn_feet_offset(scale))
    }

    fn entered(
        &self,
        zone: &str,
        from: eq_client_core::WorldPosition,
        to: eq_client_core::WorldPosition,
    ) -> Option<eq_client_core::ZoneLineDestination> {
        use eq_client_assets::regions::ZoneLine;
        use eq_client_core::{WorldPosition, ZoneLineDestination, render_position};

        let regions =
            eq_client_assets::load_zone_regions(&self.install, zone, self.layout.get()).ok()?;
        let entry = regions.zone_line_at(render_position(to))?;
        if regions.zone_line_at(render_position(from)) == Some(entry) {
            return None;
        }
        Some(match entry {
            ZoneLine::Reference(number) => ZoneLineDestination::Reference(number),
            ZoneLine::Absolute {
                zone_id,
                position: [x, y, z],
                heading,
            } => ZoneLineDestination::Absolute {
                zone_id,
                position: WorldPosition { x, y, z, heading },
            },
        })
    }
}

fn observe_world(event: &WorldEvent, settings: Option<&std::path::Path>) {
    match event {
        WorldEvent::SystemInfoReported { at } => keep_report_date(settings, *at),
        WorldEvent::Consideration(receipt) => {
            tracing::info!(
                target_id = receipt.target_id,
                raw_faction = receipt.faction,
                decoded_received_color = ?receipt.color,
                "Received consider reply"
            );
        }
        _ => {}
    }
}

/// Keeps the date a world heard this machine's account in this client's
/// own settings directory, as the official key `LastSysInfoDate` in its
/// `eqclient.ini`, where the next week's wait reads it back from first; the
/// installed client's files are only ever read. The running session
/// remembers the report itself, so a date that cannot be kept only leaves
/// the next run to report again, and the log to say why.
fn keep_report_date(settings: Option<&std::path::Path>, at: u64) {
    let Some(settings) = settings else {
        tracing::warn!("The machine's report date was not kept: no settings directory");
        return;
    };
    if let Err(error) = eq_client_assets::ui::keep_last_sysinfo_date(settings, at) {
        tracing::warn!("The machine's report date was not kept: {error}");
    }
}

/// Up to 15 printable ASCII bytes of an identity field (the login identity is
/// ASCII), or the fallback when none are left.
fn identity_field(value: Option<String>, fallback: &str) -> String {
    let field: String = value
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii() && !c.is_ascii_control())
        .take(15)
        .collect();
    if field.trim().is_empty() {
        fallback.into()
    } else {
        field
    }
}

impl Drop for SessionWorker {
    fn drop(&mut self) {
        self.receive_clock.retire();
        self.cancel.cancel();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// Sends the terminal status, then closes the event stream. The relay
/// holds it behind anything the window has yet to take, so it is never lost
/// to a busy window, and joining the worker never waits on the window.
/// `closed` is set first, so a viewer that finds the stream closed knows the
/// worker ended it, and reads why from the worker's reason.
fn end_updates(sender: relay::Relay, closed: &AtomicBool) {
    closed.store(true, Ordering::Release);
    sender.close(WorldUpdate::Connection(Link::Ended));
}

#[cfg(test)]
mod tests;
