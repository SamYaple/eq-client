//! One character: the library's session on its own thread, and the client's
//! own world fed with its news, as the window feeds it.
use anyhow::{Context, Result, bail};
use eq_client_core::{
    ClientCommand, EqMacFatigueInputs, OutboundChat, SpeedInputState, SpeedInputs, WorldEvent,
    WorldPosition, WorldUpdate,
    control::VitalsCommand,
    creation::NewCharacter,
    exchange::PlayerTrade,
    inventory::{
        InventoryActor, InventoryCommand, InventoryItem, InventoryMove, InventorySlot,
        InventoryUpdate,
    },
    money::CoinPlace,
    movement::MotionCommand,
    stamp::Stamp,
    world::{ClientWorld, Link, NoSpells, SpellCatalog},
};
use eq_network::client::{
    CancellationToken, Client, ClientConfig, ClientEvent, ClientIdentity, ConnectionStage,
    ConnectionState, RecordEvent, RunOptions, ServerProtocol,
};
use std::{
    collections::{BTreeMap, VecDeque},
    fs::File,
    io::Write,
    sync::{
        LazyLock,
        mpsc::{Receiver, SyncSender, channel, sync_channel},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

static BEGAN: LazyLock<Instant> = LazyLock::new(Instant::now);

/// Seconds since the lab began.
pub fn clock() -> f32 {
    BEGAN.elapsed().as_secs_f32()
}

/// Whether this lab runs Quarm's server and not TAKP's.
pub fn on_quarm() -> bool {
    std::env::var("LAB_SERVER").as_deref() == Ok("quarm")
}

/// Asks the server's database.
pub fn sql(query: &str) -> String {
    let out = std::process::Command::new("mariadb")
        .args([
            "-h127.0.0.1",
            "-upeq",
            "-ppeqpass",
            "peq",
            "-N",
            "-B",
            "-e",
            query,
        ])
        .output();
    match out {
        Ok(out) => {
            let error = String::from_utf8_lossy(&out.stderr);
            if !error.trim().is_empty() {
                println!("   sql error: {} for {query}", error.trim());
            }
            String::from_utf8_lossy(&out.stdout).trim().to_owned()
        }
        Err(error) => format!("no mariadb: {error}"),
    }
}

/// Numbers that look random and come back with the same seed.
pub struct Dice(pub u64);

impl Dice {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }
    pub fn roll(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 16
    }
    pub fn below(&mut self, most: usize) -> usize {
        (self.roll() % most.max(1) as u64) as usize
    }
    pub fn pick<'a, T>(&mut self, from: &'a [T]) -> Option<&'a T> {
        if from.is_empty() {
            None
        } else {
            let at = self.below(from.len());
            from.get(at)
        }
    }
    pub fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
}

enum News {
    World(WorldUpdate),
    Diagnostic(String),
    Chat(String),
    Gap(String),
    Ended(String),
}

pub fn short(event: &impl std::fmt::Debug, most: usize) -> String {
    let text = format!("{event:?}");
    if text.len() <= most {
        return text;
    }
    let end = (0..=most)
        .rev()
        .find(|at| text.is_char_boundary(*at))
        .unwrap_or(0);
    format!("{} … ({} characters)", &text[..end], text.len())
}

/// The spells as the client's installed file has them.
fn catalog() -> &'static dyn SpellCatalog {
    match crate::spells::BOOK.get() {
        Some(book) => book,
        None => &NoSpells,
    }
}

fn stage(stage: ConnectionStage) -> Link {
    match stage {
        ConnectionStage::Ready => Link::Connected,
        ConnectionStage::ConnectingZone
        | ConnectionStage::LoadingCharacter
        | ConnectionStage::EnteringWorld
        | ConnectionStage::Recording => Link::Entering,
        _ => Link::LoggingIn,
    }
}

fn news(event: ClientEvent) -> Option<News> {
    Some(match event {
        ClientEvent::World(WorldEvent::SpellTable(_)) => return None,
        ClientEvent::World(event) => News::World(WorldUpdate::Game(event)),
        ClientEvent::Status(status) => News::World(WorldUpdate::Connection(match status.state {
            ConnectionState::Connected => Link::Connected,
            ConnectionState::Zoning => Link::Zoning,
            ConnectionState::Disconnected => return None,
            ConnectionState::Stopped => Link::Ended,
            _ => Link::LoggingIn,
        })),
        ClientEvent::Progress(now) => News::World(WorldUpdate::Connection(stage(now))),
        ClientEvent::Record(record) => match record.event {
            RecordEvent::Chat(event) => News::Chat(format!(
                "{:?} from {:?} string {:?} {:?}: {:?}",
                event.channel_name,
                event.sender,
                event.string_id,
                event.arguments,
                event.message.map(|message| message.text)
            )),
            _ => return None,
        },
        ClientEvent::Gap(gap) => News::Gap(short(&*gap, 420)),
        ClientEvent::Diagnostic(text) => News::Diagnostic(short(&text, 240)),
        _ => return None,
    })
}

/// An inventory update in few words.
fn told(update: &InventoryUpdate) -> String {
    let list = |items: &[InventoryItem]| {
        items
            .iter()
            .map(|item| {
                format!(
                    "{}:{}x{}",
                    item.slot.0,
                    item.details.id,
                    item.stack_count.map_or(item.charges, |count| count as i32)
                )
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    match update {
        InventoryUpdate::Snapshot(items) => format!("snapshot of {}", items.len()),
        InventoryUpdate::Set(items) => format!("set {}", list(items)),
        InventoryUpdate::Cursor(items) => format!("onto the cursor {}", list(items)),
        InventoryUpdate::Prediction(items) => format!("prediction of {}", items.len()),
        other => short(other, 160),
    }
}

pub struct Player {
    pub name: String,
    pub world: ClientWorld,
    /// Lines of chat since they were last taken.
    pub chat: Vec<String>,
    /// What this character asked lately, for a report.
    pub asked: VecDeque<String>,
    /// Refusals of the library's own.
    pub refusals: usize,
    /// How the session ended, once it has.
    pub ended: Option<String>,
    /// Tell every update on the screen.
    pub loud: bool,
    /// The last news of the inventory, and what was asked.
    trail: VecDeque<String>,
    /// How often the inventory went from usable to not usable.
    pub went_stale: usize,
    usable: bool,
    /// How many times a zone let the character in.
    pub admissions: usize,
    /// The server's last word on this character's hit points: what they are
    /// without what gear adds, and the most they can be.
    pub reported: Option<(i32, i32)>,
    /// The speeds last worked out from the buffs and the load, in which
    /// admission and for which question of the session's.
    speed_told: Option<(usize, u64, i16, u16)>,
    speed_report: u64,
    /// Why the session refused steps.
    pub steps_refused: Vec<String>,
    /// Where the server put the character, against its own steps.
    pub put: Vec<(Instant, WorldPosition)>,
    /// When each spawn's last report came.
    heard: BTreeMap<u16, Instant>,
    /// Whether to keep what the session tells, and what it told.
    pub listening: bool,
    pub seen: Vec<String>,
    news: Receiver<News>,
    commands: SyncSender<ClientCommand>,
    cancel: CancellationToken,
    worker: Option<JoinHandle<()>>,
}

impl Drop for Player {
    fn drop(&mut self) {
        self.halt();
    }
}

impl Player {
    pub fn login(account: &str, name: &str) -> Result<Self> {
        let (protocol, server) = if on_quarm() {
            (ServerProtocol::Quarm, "Quarm Lab Server")
        } else {
            (ServerProtocol::Takp, "TAKP Lab Server")
        };
        let mut config = ClientConfig::for_protocol(protocol, account, "labpassword", server, "");
        config.host = "127.0.0.1".into();
        config.port = 6000;
        config.local_only = true;
        let client = Client::new(config, ClientIdentity::new("LAB", "lab"))?;
        let (commands, inbox) = sync_channel(32);
        let (sender, receiver) = channel();
        let cancel = CancellationToken::default();
        let mut options = RunOptions::default();
        options.reconnect = false;
        let worker = {
            let (cancel, name) = (cancel.clone(), name.to_owned());
            std::thread::spawn(move || {
                let mut file = File::options()
                    .create(true)
                    .append(true)
                    .open(format!("events-{name}.txt"))
                    .ok();
                let result = client.run_with_commands(&cancel, options, &inbox, |event| {
                    if let Some(file) = &mut file {
                        let _ = writeln!(file, "[{:8.3}] {event:?}", clock());
                    }
                    if let Some(news) = news(event) {
                        let _ = sender.send(news);
                    }
                    Ok(())
                });
                let _ = sender.send(News::Ended(format!("{result:?}")));
            })
        };
        Ok(Self {
            name: name.to_owned(),
            world: ClientWorld::default(),
            chat: Vec::new(),
            asked: VecDeque::new(),
            refusals: 0,
            ended: None,
            loud: false,
            trail: VecDeque::new(),
            went_stale: 0,
            usable: false,
            admissions: 0,
            reported: None,
            speed_told: None,
            speed_report: 0,
            steps_refused: Vec::new(),
            put: Vec::new(),
            heard: BTreeMap::new(),
            listening: false,
            seen: Vec::new(),
            news: receiver,
            commands,
            cancel,
            worker: Some(worker),
        })
    }

    pub fn say(&self, text: &str) {
        println!("[{:8.3} {}] {text}", clock(), self.name);
    }

    /// Takes everything the session has said so far.
    pub fn pump(&mut self) {
        while let Ok(news) = self.news.try_recv() {
            match news {
                News::World(update) => {
                    if self.listening
                        && let WorldUpdate::Game(event) = &update
                        && !matches!(event, WorldEvent::Position { .. } | WorldEvent::Carriers(_))
                    {
                        self.seen.push(short(event, 400));
                    }
                    if let WorldUpdate::Game(WorldEvent::Inventory(change)) = &update {
                        self.step(format!("news: {}", told(change)));
                    }
                    self.apply(&update);
                    self.watch();
                }
                News::Diagnostic(text) => self.step(format!("library: {text}")),
                News::Chat(line) => {
                    self.say(&format!("chat: {line}"));
                    self.chat.push(line);
                }
                News::Gap(gap) => {
                    // What the open pull request reads, and what is known.
                    if !["OP_GroundSpawn", "OP_Stamina", "World short name"]
                        .iter()
                        .any(|known| gap.contains(known))
                    {
                        self.say(&format!("gap: {gap}"));
                    }
                }
                News::Ended(result) => {
                    self.say(&format!("SESSION ENDED: {result}"));
                    self.ended = Some(result);
                }
            }
        }
        self.world.tick(Instant::now(), catalog());
        // As the client's `report_bleed_out` does.
        if let Some(hp) = self.world.bled_out()
            && self.alive()
        {
            self.say(&format!("bled out at {hp}, the session is told"));
            let stamp = self.stamp();
            self.send(ClientCommand::Vitals(stamp.on(VitalsCommand::BledOut)));
            self.world.take_bled_out();
        }
        self.tell_speed();
    }

    /// Tells the session what the character carries and how fast the buffs
    /// make it, as the client does. Until it knows, nobody walks.
    fn tell_speed(&mut self) {
        let Some(revision) = self.world.speed_input_revision() else {
            return;
        };
        if !self.alive() || !self.world.in_world() || self.world.is_dead() {
            return;
        }
        // Not known while a move of an item waits for the server.
        let Ok(tenths) = self.world.movement_weight() else {
            return;
        };
        let rate = crate::spells::BOOK
            .get()
            .map_or(0, |book| book.pace(self.world.buffs().spells()));
        let weight = u16::try_from(tenths / 10).unwrap_or(u16::MAX);
        let now = (self.admissions, revision, rate, weight);
        if self.speed_told == Some(now) {
            return;
        }
        self.speed_told = Some(now);
        self.speed_report += 1;
        let stamp = self.stamp();
        let command = ClientCommand::Motion(stamp.on(MotionCommand::SpeedInputs {
            revision,
            report_id: self.speed_report,
            state: SpeedInputState::Ready(SpeedInputs {
                rate,
                weight,
                capacity: 200,
                eqmac_fatigue: Some(EqMacFatigueInputs {
                    strength: 200,
                    stamina: Some(100),
                }),
            }),
        }));
        // Not among what a player asked.
        if let Err(error) = self.commands.try_send(command) {
            self.say(&format!("!! speeds not taken: {error}"));
        }
    }

    /// Where the client draws another spawn now: carried on from its last
    /// report.
    pub fn view(&self, id: u16) -> Option<(WorldPosition, f32)> {
        let age = self.heard.get(&id)?.elapsed();
        let spawn = self.world.spawn(id)?;
        Some((
            eq_client_core::entities::carried(self.world.generation(), &spawn.state, age),
            age.as_secs_f32(),
        ))
    }

    fn apply(&mut self, update: &WorldUpdate) {
        if let WorldUpdate::Game(WorldEvent::Entered { zone, .. }) = update {
            self.admissions += 1;
            self.reported = None;
            self.say(&format!("entered {zone}"));
        }
        if let WorldUpdate::Game(WorldEvent::HitPoints {
            spawn_id,
            current,
            maximum,
            ..
        }) = update
            && *spawn_id == self.own()
        {
            self.reported = Some((*current, *maximum));
        }
        match update {
            WorldUpdate::Game(WorldEvent::Position {
                spawn_id, position, ..
            }) => {
                self.heard.insert(*spawn_id, Instant::now());
                if *spawn_id == self.own() {
                    self.put.push((Instant::now(), *position));
                }
            }
            WorldUpdate::Game(WorldEvent::SameZoneRelocated(moved)) => {
                self.put.push((Instant::now(), moved.position));
            }
            _ => (),
        }
        if self.loud
            && !matches!(
                update,
                WorldUpdate::Game(WorldEvent::Position { .. } | WorldEvent::Spawns(_))
            )
        {
            self.say(&short(update, 300));
        }
        let changes = self.world.apply(update, Instant::now(), catalog());
        if let Some(reason) = changes
            .moved
            .as_ref()
            .and_then(|moved| moved.refused.clone())
        {
            self.steps_refused.push(reason);
        }
        for notice in &changes.notices {
            let text = short(notice, 300);
            if !text.starts_with("Connection") && !text.starts_with("OtherCastBegan") {
                self.say(&format!("notice: {text}"));
                if self.listening {
                    self.seen.push(format!("notice {text}"));
                }
            }
        }
        for reply in &changes.replies {
            let text = short(reply, 300);
            if text.contains("error: Some") || text.contains("Refused") {
                self.refusals += 1;
                self.say(&format!("reply: {text}"));
            }
        }
    }

    /// Runs until `pick` finds something, the session ends or time is up.
    pub fn until<T>(
        &mut self,
        what: &str,
        seconds: f32,
        mut pick: impl FnMut(&mut Self) -> Option<T>,
    ) -> Option<T> {
        let end = Instant::now() + Duration::from_secs_f32(seconds);
        loop {
            self.pump();
            if let Some(found) = pick(self) {
                return Some(found);
            }
            if self.ended.is_some() || Instant::now() >= end {
                if !what.is_empty() {
                    self.say(&format!("!! never came: {what}"));
                }
                return None;
            }
            std::thread::sleep(Duration::from_millis(8));
        }
    }

    pub fn rest(&mut self, seconds: f32) {
        self.until("", seconds, |_| None::<()>);
    }

    pub fn alive(&self) -> bool {
        self.ended.is_none()
    }

    pub fn session(&self) -> u64 {
        self.world.session_id().unwrap_or(0)
    }

    pub fn own(&self) -> u16 {
        self.world.player().map_or(0, |player| player.spawn_id)
    }

    pub fn stamp(&self) -> Stamp {
        Stamp::now(self.session())
    }

    fn step(&mut self, text: String) {
        if self.trail.len() == 40 {
            self.trail.pop_front();
        }
        self.trail.push_back(format!("[{:8.3}] {text}", clock()));
    }

    /// Tells what came before the inventory stopped being usable.
    fn watch(&mut self) {
        let inventory = self.world.inventory();
        let usable = inventory.received() && !inventory.stale();
        if self.usable && !usable && inventory.received() {
            let correcting = inventory.awaiting_correction();
            self.went_stale += 1;
            self.say(&format!("!! STALE from here on, correcting: {correcting}"));
            for line in &self.trail {
                println!("   {} before {line}", self.name);
            }
        }
        self.usable = usable;
    }

    pub fn note(&mut self, text: String) {
        self.step(format!("asked: {text}"));
        if self.asked.len() == 24 {
            self.asked.pop_front();
        }
        self.asked.push_back(format!("[{:8.3}] {text}", clock()));
    }

    pub fn send(&mut self, command: ClientCommand) {
        self.note(short(&command, 200));
        if let Err(error) = self.commands.try_send(command) {
            self.say(&format!("!! not taken: {error}"));
        }
    }

    pub fn speak(&mut self, line: &str) {
        self.send(ClientCommand::SendChat(OutboundChat::Say(line.into())));
    }

    /// Waits for the character list and enters with this player's name,
    /// creating it first if `create` says how. `entering` false stops there.
    pub fn select(&mut self, create: Option<NewCharacter>, entering: bool) -> Result<()> {
        let name = self.name.clone();
        let list = |player: &mut Self| {
            player.world.characters().map(|list| {
                (
                    list.selection_id,
                    list.characters
                        .iter()
                        .find(|one| one.name == name)
                        .map(|one| one.slot),
                )
            })
        };
        let (mut selection, mut slot) = self
            .until("the character list", 40.0, list)
            .context("no character list")?;
        if slot.is_none() {
            let Some(character) = create else {
                bail!("{name} is not on the list");
            };
            self.send(ClientCommand::CreateCharacter {
                selection_id: selection,
                character,
            });
            (selection, slot) = self
                .until("the new character", 40.0, |player| {
                    list(player).filter(|(_, slot)| slot.is_some())
                })
                .context("not created")?;
        }
        if !entering {
            return Ok(());
        }
        let before = self.admissions;
        self.send(ClientCommand::SelectCharacter {
            selection_id: selection,
            slot: slot.context("no slot")?,
            player_trade: PlayerTrade::Everyone,
        });
        self.settled(before)
    }

    /// Waits until a zone after admission number `before` has let the
    /// character in and told what they carry.
    pub fn settled(&mut self, before: usize) -> Result<()> {
        self.until("the zone", 90.0, |player| {
            (player.admissions > before
                && player.world.in_world()
                && player.world.inventory().received())
            .then_some(())
        })
        .context("not in the zone")?;
        self.rest(1.0);
        Ok(())
    }

    pub fn camp(&mut self) {
        let stamp = self.stamp();
        self.send(ClientCommand::Leave(
            stamp.on(eq_client_core::LeaveCommand::Camp),
        ));
        let session = self.session();
        self.until("the end of camping", 60.0, |player| {
            (player.world.session_id() != Some(session) && player.world.characters().is_some())
                .then_some(())
        });
    }

    /// Ends the session and waits for its thread.
    pub fn halt(&mut self) {
        self.cancel.cancel();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }

    pub fn stop(self) {
        drop(self);
    }

    // What the client's windows do.

    pub fn actor(&self) -> Option<InventoryActor> {
        let player = self.world.player()?;
        let exchange = self.world.exchange();
        Some(InventoryActor {
            bank_access: self.world.banker_in_reach().is_some(),
            deity: player.deity,
            dual_wield: player
                .skills
                .as_ref()
                .and_then(|skills| skills.get(22))
                .copied(),
            class: player.class,
            race: player.race,
            level: player.level,
            trade_slots: exchange.map_or(0, eq_client_core::world::Exchange::trade_slots),
            trade_no_drop: exchange
                .is_none_or(|exchange| exchange.partner == eq_client_core::exchange::Partner::Npc),
            world_container: self.world.container().is_some(),
        })
    }

    /// Asks for an item move as a click does; what the client itself refuses
    /// comes back as an error and goes nowhere.
    pub fn move_item(
        &mut self,
        from: InventorySlot,
        to: InventorySlot,
        quantity: eq_client_core::inventory::MoveQuantity,
    ) -> Result<()> {
        let actor = self.actor().context("no player")?;
        let request = self.stamp().on(InventoryMove {
            revision: self.world.inventory().revision(),
            sequence: None,
            from,
            to,
            quantity,
        });
        let commands = self.commands.clone();
        self.world
            .queue_inventory_move(request, actor, |_, request| {
                commands.try_send(ClientCommand::Inventory(
                    request.clone().map(InventoryCommand::Move),
                ))?;
                Ok(())
            })?;
        let text = format!("move {} -> {} {quantity:?}", from.0, to.0);
        self.note(text);
        Ok(())
    }

    /// Everything the character owns, as the client shows it.
    pub fn holdings(&self) -> BTreeMap<String, String> {
        let mut all = BTreeMap::new();
        let inventory = self.world.inventory();
        let told = |item: &InventoryItem| {
            format!(
                "{} {} x{:?} charges {} bag {}",
                item.details.id, item.details.name, item.stack_count, item.charges, item.bag_slots
            )
        };
        for (slot, item) in inventory.items() {
            all.insert(format!("slot {:05}", slot.0), told(item));
        }
        for (at, group) in inventory.queued().enumerate() {
            for item in group {
                all.insert(format!("queued {at} {}", item.slot.0), told(item));
            }
        }
        for place in [CoinPlace::Purse, CoinPlace::Bank, CoinPlace::Cursor] {
            all.insert(
                format!("coins {place:?}"),
                format!("{:?}", self.world.coins_in(place)),
            );
        }
        all
    }
}

/// Tells what differs between what the client believed and what the server
/// says; true when nothing does.
pub fn same(
    who: &str,
    believed: &BTreeMap<String, String>,
    said: &BTreeMap<String, String>,
) -> bool {
    let mut same = true;
    let keys: std::collections::BTreeSet<_> = believed.keys().chain(said.keys()).collect();
    for key in keys {
        let (one, other) = (believed.get(key), said.get(key));
        if one != other {
            same = false;
            println!("   DIFFERS {who} {key}: client {one:?}, server {other:?}");
        }
    }
    same
}
