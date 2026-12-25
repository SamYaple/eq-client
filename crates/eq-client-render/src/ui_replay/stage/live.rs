//! The whole client, its windows and all, played at random against a private
//! server on this machine. Only for a check in this fork.
use super::*;
use crate::{coins::CoinBox, online::OnlineState, windows::SlotButton};
use eq_client_core::{
    inventory::{InventoryCommand, InventoryItem, InventorySlot},
    money::{Coin, CoinPlace},
    world::ClientWorld,
};
use eq_network::client::{
    CancellationToken, Client, ClientConfig, ClientEvent, ClientIdentity, ConnectionStage,
    ConnectionState, RecordEvent, RunOptions, ServerProtocol,
};
use std::{
    collections::VecDeque,
    sync::{Arc, LazyLock, Mutex, mpsc::SyncSender as Sender},
    thread::JoinHandle,
};

static BEGAN: LazyLock<Instant> = LazyLock::new(Instant::now);

fn clock() -> f32 {
    BEGAN.elapsed().as_secs_f32()
}

struct Dice(u64);

impl Dice {
    fn roll(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 16
    }
    fn below(&mut self, most: usize) -> usize {
        (self.roll() % most.max(1) as u64) as usize
    }
    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
    fn pick<'a, T>(&mut self, from: &'a [T]) -> Option<&'a T> {
        let at = self.below(from.len());
        from.get(at)
    }
}

fn sql(query: &str) -> String {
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
        .output()
        .expect("mariadb runs");
    let error = String::from_utf8_lossy(&out.stderr);
    if !error.trim().is_empty() {
        println!("   sql error: {} for {query}", error.trim());
    }
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// The library's slot for a slot number in the server's table.
const fn slot_of(stored: i32) -> i32 {
    match stored {
        0 => 30,
        250..=339 | 2030..=2109 => stored + 1,
        _ => stored,
    }
}

/// Rows in a bag's places where no bag is, or past its size, are left over:
/// the server keeps them when a bag gives its slot to something else, and
/// passes over them at the next login.
fn stored(id: &str) -> BTreeMap<i32, String> {
    let rows: Vec<(i32, String, i32)> = sql(&format!(
        "SELECT ci.slotid,ci.itemid,ci.charges,IF(i.itemclass=1,i.bagslots,0) \
         FROM character_inventory ci LEFT JOIN items i ON i.id=ci.itemid \
         WHERE ci.id={id} ORDER BY ci.slotid"
    ))
    .lines()
    .filter_map(|line| {
        let mut cells = line.split('\t');
        let slot = slot_of(cells.next()?.parse().ok()?);
        let what = format!("{} x{}", cells.next()?, cells.next()?);
        Some((slot, what, cells.next()?.parse().unwrap_or(0)))
    })
    .collect();
    let bags: BTreeMap<i32, i32> = rows.iter().map(|(slot, _, size)| (*slot, *size)).collect();
    rows.into_iter()
        .filter(|(slot, ..)| {
            InventorySlot(*slot).parent().is_none_or(|(parent, cell)| {
                bags.get(&parent.0)
                    .is_some_and(|size| *size > 0 && i32::from(cell) < 10)
            })
        })
        .map(|(slot, what, _)| (slot, what))
        .collect()
}

/// A command, a move in one line.
fn told(command: &ClientCommand) -> String {
    if let ClientCommand::Inventory(stamped) = command
        && let InventoryCommand::Move(asked) = &stamped.command
    {
        return format!(
            "Move({} to {}, {:?})",
            asked.from.0, asked.to.0, asked.quantity
        );
    }
    short(command, 220)
}

fn shown_items(world: &ClientWorld) -> BTreeMap<i32, String> {
    let told = |item: &InventoryItem| {
        format!(
            "{} x{}",
            item.details.id,
            item.stack_count.map_or(item.charges, |count| count as i32)
        )
    };
    let inventory = world.inventory();
    let mut all: BTreeMap<i32, String> = inventory
        .items()
        .iter()
        .map(|(slot, item)| (slot.0, told(item)))
        .collect();
    for (at, group) in inventory.queued().enumerate() {
        if let Some(item) = group.first() {
            all.insert(8001 + at as i32, told(item));
        }
    }
    all
}

fn stored_coins(id: &str) -> String {
    sql(&format!(
        "SELECT platinum,gold,silver,copper,platinum_bank,gold_bank,silver_bank,copper_bank,\
         platinum_cursor,gold_cursor,silver_cursor,copper_cursor FROM character_currency WHERE id={id}"
    ))
}

fn shown_coins(world: &ClientWorld) -> String {
    let mut all = Vec::new();
    for place in [CoinPlace::Purse, CoinPlace::Bank, CoinPlace::Cursor] {
        for coin in Coin::ALL {
            all.push(
                world
                    .coins_in(place)
                    .map_or("?".to_owned(), |coins| coins.of(coin).to_string()),
            );
        }
    }
    all.join("\t")
}

/// What the app makes of a session's event for the window
/// (`apps/eq-client/src/session.rs`).
fn update_of(event: ClientEvent) -> Option<WorldUpdate> {
    match event {
        ClientEvent::World(WorldEvent::SpellTable(_)) => None,
        ClientEvent::World(event) => Some(WorldUpdate::Game(event)),
        ClientEvent::Status(status) => Some(WorldUpdate::Connection(match status.state {
            ConnectionState::Connected => Link::Connected,
            ConnectionState::Zoning => Link::Zoning,
            ConnectionState::Disconnected => return None,
            ConnectionState::Stopped => Link::Ended,
            _ => Link::LoggingIn,
        })),
        ClientEvent::Progress(stage) => Some(WorldUpdate::Connection(match stage {
            ConnectionStage::Ready => Link::Connected,
            ConnectionStage::ConnectingZone
            | ConnectionStage::LoadingCharacter
            | ConnectionStage::EnteringWorld
            | ConnectionStage::Recording => Link::Entering,
            _ => Link::LoggingIn,
        })),
        ClientEvent::Record(record) => match record.event {
            RecordEvent::Chat(event) => {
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
                            channel: event.channel_name,
                            sender: event.sender,
                            target: event.target,
                            message,
                            source: eq_client_core::chat::Source::Server,
                            message_type: event.message_type,
                            tongue: None,
                        })
                    })
            }
            _ => None,
        },
        _ => None,
    }
}

fn short(event: &impl std::fmt::Debug, most: usize) -> String {
    let text = format!("{event:?}");
    text.chars().take(most).collect()
}

struct Play {
    name: String,
    id: String,
    dice: Dice,
    stage: Stage,
    commands: Sender<ClientCommand>,
    cancel: CancellationToken,
    worker: Option<JoinHandle<()>>,
    ended: Arc<Mutex<Option<String>>>,
    /// What was clicked and what the client asked for lately.
    did: VecDeque<String>,
    tally: BTreeMap<String, usize>,
    faults: usize,
    frames: usize,
    slowest: Duration,
    /// Whether the inventory was usable a frame ago.
    usable: bool,
}

impl Drop for Play {
    fn drop(&mut self) {
        self.cancel.cancel();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// A new client and its session, on the way into the world.
fn begin(
    name: &str,
) -> (
    Stage,
    Sender<ClientCommand>,
    CancellationToken,
    JoinHandle<()>,
    Arc<Mutex<Option<String>>>,
) {
    let mut stage = Stage::before_play(&Setup {
        size: UVec2::new(1920, 1080),
        scale: 1.0,
        ui_scale: 1.0,
        ..Setup::default()
    });
    stage.now = Instant::now();
    let (protocol, server) = match std::env::var("LAB_SERVER").as_deref() {
        Ok("quarm") => (ServerProtocol::Quarm, "Quarm Lab Server"),
        _ => (ServerProtocol::Takp, "TAKP Lab Server"),
    };
    let mut config = ClientConfig::for_protocol(
        protocol,
        &format!("lab{name}").to_lowercase(),
        "labpassword",
        server,
        name,
    );
    config.host = "127.0.0.1".into();
    config.port = 6000;
    config.local_only = true;
    let client = Client::new(config, ClientIdentity::new("LAB", "lab")).expect("a client");
    let (commands, inbox) = sync_channel(32);
    let updates = stage.updates.clone();
    let cancel = CancellationToken::default();
    let ended = Arc::new(Mutex::new(None));
    let mut options = RunOptions::default();
    options.reconnect = false;
    let worker = {
        let (cancel, ended, name) = (cancel.clone(), ended.clone(), name.to_owned());
        std::thread::spawn(move || {
            let result = client.run_with_commands(&cancel, options, &inbox, |event| {
                if let ClientEvent::Gap(gap) = &event {
                    println!("[{:8.3} {name}] gap: {}", clock(), short(&**gap, 300));
                }
                if let Some(update) = update_of(event) {
                    let _ = updates.send(update);
                }
                Ok(())
            });
            *ended.lock().unwrap() = Some(format!("{result:?}"));
        })
    };
    (stage, commands, cancel, worker, ended)
}

impl Play {
    fn new(name: &str, seed: u64) -> Self {
        let (stage, commands, cancel, worker, ended) = begin(name);
        Self {
            name: name.to_owned(),
            id: sql(&format!(
                "SELECT id FROM character_data WHERE name='{name}'"
            )),
            dice: Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1),
            stage,
            commands,
            cancel,
            worker: Some(worker),
            ended,
            did: VecDeque::new(),
            tally: BTreeMap::new(),
            faults: 0,
            frames: 0,
            slowest: Duration::ZERO,
            usable: false,
        }
    }

    /// Ends this client and its session and starts another.
    fn again(&mut self) {
        self.cancel.cancel();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        let (stage, commands, cancel, worker, ended) = begin(&self.name);
        self.stage = stage;
        self.commands = commands;
        self.cancel = cancel;
        self.worker = Some(worker);
        self.ended = ended;
        self.did.clear();
    }

    fn say(&self, text: &str) {
        println!("[{:8.3} {}] {text}", clock(), self.name);
    }

    fn count(&mut self, what: impl Into<String>) {
        *self.tally.entry(what.into()).or_default() += 1;
    }

    fn note(&mut self, text: String) {
        if self.did.len() == 40 {
            self.did.pop_front();
        }
        self.did.push_back(format!("[{:8.3}] {text}", clock()));
    }

    fn world(&self) -> &ClientWorld {
        self.stage.app.world().resource::<OnlineState>().world()
    }

    /// One frame at the clock's own pace, at most thirty a second.
    fn frame(&mut self) {
        let next = self.stage.now + Duration::from_millis(33);
        let now = Instant::now();
        if next > now {
            std::thread::sleep(next - now);
        }
        let after = Instant::now() - self.stage.now;
        let began = Instant::now();
        self.stage.update(after);
        self.slowest = self.slowest.max(began.elapsed());
        self.frames += 1;
        let (received, stale) = {
            let inventory = self.world().inventory();
            (inventory.received(), inventory.stale())
        };
        if self.usable && received && stale {
            self.say("!! STALE from here on");
            self.count("the inventory went stale");
            self.history();
        }
        self.usable = received && !stale;
        let commands: Vec<ClientCommand> = self.stage.commands.try_iter().collect();
        for command in commands {
            let text = told(&command);
            if !text.starts_with("Motion") && !text.starts_with("Step") {
                self.note(format!("asked {text}"));
                let kind: String = text
                    .split(['{', '('])
                    .take(3)
                    .last()
                    .unwrap_or("")
                    .chars()
                    .take(40)
                    .collect();
                self.count(format!("asked {kind}"));
            }
            if self.commands.try_send(command).is_err() {
                self.count("the session took no more");
            }
        }
    }

    fn frames(&mut self, count: usize) {
        for _ in 0..count {
            self.frame();
        }
    }

    fn until(&mut self, seconds: f32, mut done: impl FnMut(&Self) -> bool) -> bool {
        let end = Instant::now() + Duration::from_secs_f32(seconds);
        loop {
            self.frame();
            if done(self) {
                return true;
            }
            if Instant::now() > end || self.over() {
                return false;
            }
        }
    }

    fn over(&self) -> bool {
        self.ended.lock().unwrap().is_some()
    }

    /// Everything of this kind on the screen, with its middle.
    fn on_screen<C: Component + Clone>(&mut self) -> Vec<(C, Vec2)> {
        let world = self.stage.app.world_mut();
        world
            .query::<(&C, &ComputedNode, &UiGlobalTransform, &InheritedVisibility)>()
            .iter(world)
            .filter(|(_, node, _, seen)| seen.get() && node.size().min_element() > 0.0)
            .map(|(what, _, at, _)| (what.clone(), at.translation))
            .collect()
    }

    /// The middle of everything of this kind on the screen.
    fn spots<C: Component>(&mut self) -> Vec<Vec2> {
        let world = self.stage.app.world_mut();
        world
            .query_filtered::<(&ComputedNode, &UiGlobalTransform, &InheritedVisibility), With<C>>()
            .iter(world)
            .filter(|(node, _, seen)| seen.get() && node.size().min_element() > 0.0)
            .map(|(_, at, _)| at.translation)
            .collect()
    }

    fn click(&mut self, at: Vec2, button: MouseButton, held: Option<KeyCode>) {
        if let Some(key) = held {
            self.stage.input(
                Input::Key {
                    key,
                    down: true,
                    repeat: false,
                },
                None,
            );
        }
        self.stage.input(Input::Move(at), None);
        self.frame();
        self.stage.input(Input::Button(button, true), None);
        let long = self.dice.below(3);
        self.frames(1 + long);
        self.stage.input(Input::Button(button, false), None);
        self.frame();
        if let Some(key) = held {
            self.stage.input(
                Input::Key {
                    key,
                    down: false,
                    repeat: false,
                },
                None,
            );
        }
    }

    /// Runs script lines as the player's own; false when a step failed.
    fn script(&mut self, text: &str) -> bool {
        let program = match crate::script::Program::parse(text, Path::new(".")) {
            Ok(program) => program,
            Err(error) => {
                self.say(&format!("!! no script: {error}"));
                return false;
            }
        };
        self.note(format!("script {text}"));
        let script = {
            let settings = self.stage.app.world().resource::<crate::ViewerSettings>();
            crate::script::Script::for_viewer(program, &settings.0, true)
        };
        self.stage.app.insert_resource(script);
        let end = Instant::now() + Duration::from_secs(20);
        self.frames(2);
        loop {
            let phase = self
                .stage
                .app
                .world()
                .resource::<crate::script::RunStatus>()
                .phase();
            match phase {
                crate::script::Phase::Completed => return true,
                crate::script::Phase::Failed => return false,
                _ => (),
            }
            if Instant::now() > end || self.over() {
                return false;
            }
            self.frame();
        }
    }

    /// Logs in again. The server keeps a character that left without camping
    /// for up to a minute, and lets no other in before.
    fn anew(&mut self) -> bool {
        for _ in 0..8 {
            self.cancel.cancel();
            std::thread::sleep(Duration::from_secs(15));
            self.again();
            if self.enter() {
                return true;
            }
        }
        self.faults += 1;
        self.say("!! no way in again");
        false
    }

    /// Waits for the zone, then opens the inventory with the lab's skin.
    fn enter(&mut self) -> bool {
        // The zone's own files are not here, so its entry looks for none.
        self.stage
            .app
            .world_mut()
            .resource_mut::<crate::ViewerSettings>()
            .0
            .eq_directory = None;
        let came = self.until(120.0, |play| {
            play.world().in_world() && play.world().inventory().received()
        });
        if !came {
            let ended = self.ended.lock().unwrap().clone();
            self.say(&format!("!! not in the zone: {ended:?}"));
            return false;
        }
        self.frames(5);
        let folder = std::env::var("LIVE_SKIN").expect("LIVE_SKIN names the lab's skin");
        self.stage
            .app
            .world_mut()
            .resource_mut::<crate::ViewerSettings>()
            .0
            .eq_directory = Some(folder.into());
        self.stage
            .app
            .world_mut()
            .resource_mut::<Shown>()
            .choose(WindowId::Inventory, true);
        self.frames(30);
        true
    }

    fn agrees(&mut self, when: &str) -> bool {
        self.until(6.0, |play| !play.world().inventory_moves_pending());
        self.frames(20);
        for attempt in 0..3 {
            if self.over() || !self.world().in_world() {
                return true;
            }
            let (server, purse) = (stored(&self.id), stored_coins(&self.id));
            let (client, wallet) = (shown_items(self.world()), shown_coins(self.world()));
            if server == client && purse == wallet {
                self.count(format!("agreed {when}"));
                return true;
            }
            if attempt < 2 {
                self.frames(45);
                continue;
            }
            self.faults += 1;
            self.say(&format!("!! DIFFERENT {when}"));
            for key in server
                .keys()
                .chain(client.keys())
                .copied()
                .collect::<BTreeSet<_>>()
            {
                if server.get(&key) != client.get(&key) {
                    println!(
                        "   {} slot {key}: client {:?}, server {:?}",
                        self.name,
                        client.get(&key),
                        server.get(&key)
                    );
                }
            }
            if purse != wallet {
                println!("   {} coins: client {wallet}, server {purse}", self.name);
            }
            self.history();
        }
        false
    }

    fn history(&self) {
        for line in &self.did {
            println!("   {} {line}", self.name);
        }
    }

    /// Selects the nearest spawn of this class and opens its service.
    fn visit(&mut self, class: u8) -> bool {
        let found = {
            let world = self.world();
            let Some(own) = world.player().map(|player| player.position) else {
                return false;
            };
            world
                .spawns()
                .values()
                .filter(|spawn| spawn.state.class == Some(class))
                .map(|spawn| {
                    let at = spawn.state.position;
                    ((own.x - at.x).hypot(own.y - at.y), spawn.state.spawn_id)
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
        };
        let Some((_, id)) = found.filter(|found| found.0 < 100.0) else {
            self.count("nobody near");
            return false;
        };
        self.make_use(id)
    }

    /// Selects a spawn and opens what it offers.
    fn make_use(&mut self, id: u16) -> bool {
        self.stage
            .app
            .world_mut()
            .resource_scope(|world, mut online: Mut<OnlineState>| {
                let outbox = world.resource::<crate::outbox::Outbox>();
                crate::target::select(&mut online, outbox, Some(id));
            });
        self.until(3.0, |play| play.world().target().selected == Some(id));
        self.frames(3);
        let tuple = {
            let world = self.world();
            world
                .session_id()
                .zip(world.spawn(id).map(|spawn| spawn.revision))
        };
        let Some((admission, revision)) = tuple else {
            return false;
        };
        self.script(&format!("interact({admission}, {id}, {revision})"))
    }

    /// One thing a player would do with the mouse.
    fn act(&mut self) {
        // An open question or amount is answered first, mostly.
        let shown = |play: &Self, id| play.stage.app.world().resource::<Shown>().displayed(id);
        if shown(self, WindowId::Quantity) && self.dice.chance(85) {
            let answers = self.on_screen::<crate::inventory::SplitAction>();
            if let Some((_, at)) = self.dice.pick(&answers).cloned() {
                if self.dice.chance(50) {
                    let sliders = self.spots::<crate::inventory::quantity::AmountSlider>();
                    if let Some(slider) = self.dice.pick(&sliders).copied() {
                        let off = Vec2::new(self.dice.below(160) as f32 - 80.0, 0.0);
                        self.click(slider + off, MouseButton::Left, None);
                    }
                }
                self.note(format!("answered the amount at {at}"));
                self.click(at, MouseButton::Left, None);
                self.count("answered an amount");
                return;
            }
        }
        match self.dice.below(100) {
            0..=54 => {
                let slots = self.on_screen::<SlotButton>();
                let filled: Vec<(SlotButton, Vec2)> = {
                    let items = self.world().inventory().items();
                    let full = items.contains_key(&InventorySlot::CURSOR);
                    slots
                        .iter()
                        .filter(|(slot, _)| full || items.contains_key(&slot.0))
                        .cloned()
                        .collect()
                };
                let Some((slot, at)) = self.dice.pick(&filled).cloned() else {
                    self.count("no slot on the screen");
                    return;
                };
                let (button, held) = match self.dice.below(100) {
                    0..=69 => (MouseButton::Left, None),
                    70..=79 => (MouseButton::Left, Some(KeyCode::ShiftLeft)),
                    80..=87 => (MouseButton::Left, Some(KeyCode::ControlLeft)),
                    _ => (MouseButton::Right, None),
                };
                self.note(format!("clicked slot {} {button:?} {held:?}", slot.0.0));
                self.click(at, button, held);
                self.count(format!("clicked a slot {button:?} {held:?}"));
            }
            55..=69 => {
                let boxes = self.on_screen::<CoinBox>();
                let Some((coins, at)) = self.dice.pick(&boxes).cloned() else {
                    return;
                };
                let held = self.dice.chance(20).then_some(KeyCode::ShiftLeft);
                self.note(format!("clicked {coins:?} {held:?}"));
                self.click(at, MouseButton::Left, held);
                self.count("clicked coins");
            }
            70..=74 => {
                if self.world().merchant().is_none() {
                    self.settle();
                    self.close(WindowId::Bank);
                    let opened =
                        self.visit(41) && self.until(5.0, |play| play.world().merchant().is_some());
                    self.count(format!("went to the shop {opened}"));
                    self.frames(15);
                }
                for _ in 0..2 + self.dice.below(6) {
                    if self.world().merchant().is_some() {
                        self.shop();
                    }
                }
            }
            75..=77 => {
                if !shown(self, WindowId::Bank) {
                    let opened = self.visit(40);
                    self.count(format!("went to the bank {opened}"));
                    self.frames(5);
                }
            }
            78..=82 => self.plunder(),
            83..=91 => {
                // Any control at all.
                let all = self.spots::<Interaction>();
                if let Some(at) = self.dice.pick(&all).copied() {
                    self.note(format!("clicked something at {at}"));
                    self.click(at, MouseButton::Left, None);
                    self.count("clicked something");
                }
            }
            92..=94 => {
                let key = [KeyCode::KeyI, KeyCode::Escape, KeyCode::KeyB, KeyCode::Tab]
                    [self.dice.below(4)];
                self.note(format!("pressed {key:?}"));
                self.stage.input(
                    Input::Key {
                        key,
                        down: true,
                        repeat: false,
                    },
                    None,
                );
                self.frame();
                self.stage.input(
                    Input::Key {
                        key,
                        down: false,
                        repeat: false,
                    },
                    None,
                );
                self.frame();
                self.count("pressed a key");
            }
            _ => {
                let still = self.dice.below(60);
                self.frames(still);
            }
        }
        if !shown(self, WindowId::Inventory) {
            self.stage
                .app
                .world_mut()
                .resource_mut::<Shown>()
                .choose(WindowId::Inventory, true);
            self.frames(3);
        }
    }

    /// Opens a corpse of this character's own and takes things from it.
    fn plunder(&mut self) {
        if self.world().loot().is_none() {
            self.settle();
            self.close(WindowId::Bank);
            let corpses: Vec<u16> = self
                .world()
                .spawns()
                .values()
                .filter(|spawn| eq_client_core::entities::owns_corpse(&self.name, &spawn.state))
                .map(|spawn| spawn.state.spawn_id)
                .collect();
            let Some(id) = self.dice.pick(&corpses).copied() else {
                self.count("no corpse of their own left");
                return;
            };
            let opened = self.make_use(id)
                && self.until(6.0, |play| {
                    play.world().loot().is_some_and(|loot| loot.listed)
                });
            self.count(format!("opened a corpse {opened}"));
            self.frames(10);
        }
        for _ in 0..2 + self.dice.below(8) {
            let actions = self.on_screen::<crate::trade::Action>();
            let Some((action, at)) = self.dice.pick(&actions).cloned() else {
                return;
            };
            let item = matches!(action, crate::trade::Action::Take { .. });
            if !item && self.dice.chance(60) {
                continue;
            }
            let button = if item && self.dice.chance(50) {
                MouseButton::Right
            } else {
                MouseButton::Left
            };
            self.note(format!("clicked {action:?} {button:?}"));
            self.click(at, button, None);
            self.count(format!("looting: {}", short(&action, 6)));
            let still = self.dice.below(40);
            self.frames(still);
            // What came onto the cursor mostly goes somewhere first.
            if self.dice.chance(80) {
                self.settle();
            }
        }
    }

    fn close(&mut self, window: WindowId) {
        self.stage
            .app
            .world_mut()
            .resource_mut::<Shown>()
            .choose(window, false);
        self.frames(2);
    }

    /// Something in the open shop.
    fn shop(&mut self) {
        let wares = self.spots::<crate::trade::MerchantSlot>();
        if self.dice.chance(60)
            && let Some(at) = self.dice.pick(&wares).copied()
        {
            self.note("clicked a ware".into());
            self.click(at, MouseButton::Left, None);
        } else {
            let slots = self.on_screen::<SlotButton>();
            if let Some((slot, at)) = self.dice.pick(&slots).cloned() {
                self.note(format!("clicked slot {} in the shop", slot.0.0));
                self.click(at, MouseButton::Left, None);
            }
        }
        let actions = self.on_screen::<crate::trade::Action>();
        if let Some((action, at)) = self.dice.pick(&actions).cloned() {
            self.note(format!("clicked {action:?}"));
            self.click(at, MouseButton::Left, None);
            self.count("clicked in the shop");
        }
        let still = self.dice.below(30);
        self.frames(still);
    }

    /// Puts away what the cursor holds and closes what is open.
    fn settle(&mut self) {
        for _ in 0..40 {
            let (item, coins) = {
                let world = self.world();
                (
                    world
                        .inventory()
                        .items()
                        .contains_key(&InventorySlot::CURSOR),
                    world
                        .coins_in(CoinPlace::Cursor)
                        .is_some_and(|coins| !coins.is_empty()),
                )
            };
            if coins {
                let boxes = self.on_screen::<CoinBox>();
                if let Some((_, at)) = self.dice.pick(&boxes).cloned() {
                    self.click(at, MouseButton::Left, None);
                }
            } else if item {
                let slots = self.on_screen::<SlotButton>();
                let empty: Vec<Vec2> = {
                    let items = self.world().inventory().items();
                    slots
                        .iter()
                        .filter(|(slot, _)| slot.0.0 >= 22 && !items.contains_key(&slot.0))
                        .map(|(_, at)| *at)
                        .collect()
                };
                match self.dice.pick(&empty).copied() {
                    Some(at) => self.click(at, MouseButton::Left, None),
                    None => return,
                }
            } else {
                return;
            }
            self.frames(8);
        }
    }

    fn play(&mut self, end: Instant) {
        if !self.enter() {
            self.faults += 1;
            return;
        }
        let there = self.on_screen::<SlotButton>().len();
        self.say(&format!(
            "in the zone, {} things, {there} slots on the screen, windows {:?}",
            shown_items(self.world()).len(),
            {
                let shown = self.stage.app.world().resource::<Shown>();
                shown
                    .ids()
                    .filter(|id| shown.displayed(*id))
                    .map(|id| id.key().into_owned())
                    .collect::<Vec<_>>()
            }
        ));
        self.agrees("at the first login");
        while Instant::now() < end {
            for _ in 0..10 + self.dice.below(20) {
                if self.over() || !self.world().in_world() {
                    break;
                }
                self.act();
                let still = self.dice.below(12);
                self.frames(still);
            }
            if self.over() || !self.world().in_world() {
                let ended = self.ended.lock().unwrap().clone();
                self.faults += 1;
                self.say(&format!("!! out of the zone: {ended:?}"));
                self.count("out of the zone");
                self.history();
                if !self.anew() {
                    return;
                }
                self.agrees("after being thrown out");
                continue;
            }
            if self.dice.chance(60) {
                self.settle();
            }
            let agrees = self.agrees("while playing");
            if !agrees || self.world().inventory().stale() {
                if !self.anew() {
                    return;
                }
                self.agrees("after a new login");
            }
        }
    }
}

#[test]
#[ignore = "needs the lab's private server"]
fn plays_a_private_server() {
    let number = |name: &str, usual: u64| {
        std::env::var(name)
            .ok()
            .and_then(|text| text.parse().ok())
            .unwrap_or(usual)
    };
    let names = std::env::var("LIVE_NAMES").expect("LIVE_NAMES lists the characters");
    let end = Instant::now() + Duration::from_secs(number("LIVE_SECONDS", 300));
    let seed = number("LIVE_SEED", 1);
    let report = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for (at, name) in names.split(',').enumerate() {
            let report = &report;
            std::thread::Builder::new()
                .stack_size(16 << 20)
                .spawn_scoped(scope, move || {
                    std::thread::sleep(Duration::from_secs(3 * at as u64));
                    let mut play = Play::new(name, seed * 1000 + at as u64);
                    play.play(end);
                    let mut lines = vec![format!(
                        "== {name}: {} faults, {} frames, slowest {:?}",
                        play.faults, play.frames, play.slowest
                    )];
                    lines.extend(
                        play.tally
                            .iter()
                            .map(|(what, count)| format!("   {name} {count:6} {what}")),
                    );
                    report.lock().unwrap().push(lines.join("\n"));
                })
                .expect("a thread");
        }
    });
    println!("\n== REPORT");
    for lines in report.lock().unwrap().iter() {
        println!("{lines}");
    }
}
