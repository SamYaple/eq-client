//! What the player gets in the very frame in which the session's news opens
//! or closes something: the loot and merchant windows, the bank and auto
//! attack. These drive the frame's own order (the news, then the inventory,
//! combat and trade input, then the drawing) and read only what leaves for
//! the session, what is said and what is drawn, so they say nothing about
//! where the facts are kept.
use crate::controls_base::Button;
use crate::{
    chat::ChatState,
    inventory::SlotButton,
    keys::Act,
    online::{OnlineState, testing},
    outbox::Outbox,
    windows::{Shown, WindowId},
};
use bevy::prelude::*;
use eq_client_core::{
    CampStatus, Capability, ClientCommand, SpawnKind, SpawnState, WorldEvent, WorldPosition,
    WorldUpdate,
    combat::CombatCommand,
    exchange::ExchangeUpdate,
    inventory::{InventoryCommand, InventoryItem, InventorySlot, InventoryUpdate},
    loot::{LootCommand, LootResponse, LootUpdate},
    merchant::{MerchantCommand, MerchantItem, MerchantUpdate},
    stamp::Stamped,
    world::Link,
};
use std::sync::mpsc::{self, Receiver, Sender};

const PLAYER: u16 = 7;
const CORPSE: u16 = 9;
const MERCHANT: u16 = 8;
const BANKER: u16 = 40;
const CARRIED: i32 = 22;
const BANKED: i32 = 2000;

struct Host {
    app: App,
    news: Sender<WorldUpdate>,
    sent: Receiver<ClientCommand>,
    /// The player opened the inventory themselves.
    had_inventory: bool,
}

fn npc(spawn_id: u16, name: &str, class: u8, kind: SpawnKind) -> SpawnState {
    SpawnState {
        name: name.into(),
        class: Some(class),
        kind,
        pet_owner: None,
        ..testing::pet(spawn_id, 0)
    }
}

fn arrival(session_id: u64) -> WorldUpdate {
    WorldUpdate::Game(WorldEvent::Entered {
        capabilities: Capability::ALL.to_vec(),
        choices: Vec::new(),
        session_id,
        zone: "example".into(),
        player: Box::new(testing::player(PLAYER)),
        far_clip: None,
        server: eq_client_core::stand_in_server(eq_client_core::GameDialect::default()),
        zone_id: 0,
    })
}

impl Host {
    /// A player in the world beside a corpse and a merchant, with items to
    /// sell, and the skin's merchant window, whose shop takes a click on a
    /// carried item as the choice of what to sell.
    fn new() -> Self {
        use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
        let mut app = crate::testing::app();
        let mut online = OnlineState::new(false);
        testing::generation(&mut online, eq_client_core::GameDialect::Titanium);
        testing::admit(&mut online, 1, testing::player(PLAYER));
        testing::spawns(
            &mut online,
            vec![
                npc(CORPSE, "a_rat000", 1, SpawnKind::NpcCorpse),
                npc(MERCHANT, "Synthetic_merchant000", 41, SpawnKind::Npc),
            ],
        );
        testing::inventory(
            &mut online,
            InventoryUpdate::Snapshot(vec![single(CARRIED), single(BANKED)]),
        );
        let (commands, sent) = mpsc::sync_channel(16);
        let (news, updates) = mpsc::channel();
        app.add_systems(Startup, |mut commands: Commands| {
            crate::inventory::spawn(&mut commands);
        });
        app.insert_resource(online)
            .insert_resource(crate::online::Updates(std::sync::Mutex::new(Some(updates))))
            .insert_resource(Outbox::new(Some(commands)))
            .insert_resource(crate::skinned::Skinned::of(&[WindowId::Merchant]))
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<Assets<SkinnedMeshInverseBindposes>>()
            .add_systems(
                Update,
                (
                    crate::online::receive,
                    crate::windows::raise_opened,
                    crate::inventory::input,
                    crate::combat::input,
                    crate::trade::loot_range::input,
                    crate::trade::input,
                    crate::trade::no_drop::confirm,
                    crate::inventory::alongside::follow,
                    crate::inventory::update,
                    crate::trade::present,
                    crate::give::window,
                    crate::item_slots::frames,
                )
                    .chain(),
            );
        let settings = &mut app.world_mut().resource_mut::<crate::ViewerSettings>().0;
        settings.installed_client = eq_client_assets::ui::InstalledClient::Titanium;
        settings.eq_directory = Some("synthetic-install".into());
        crate::keys::testing::install(&mut app);
        for (act, key) in [
            (Act::Loot, KeyCode::KeyL),
            (Act::Trade, KeyCode::KeyU),
            (Act::Attack, KeyCode::KeyA),
        ] {
            crate::keys::testing::bind(&mut app, act, crate::keys::Chord::key(key));
        }
        app.update();
        Self {
            app,
            news,
            sent,
            had_inventory: false,
        }
    }

    /// Queues news the next frame receives.
    fn tell(&self, event: WorldEvent) {
        self.news.send(WorldUpdate::Game(event)).unwrap();
    }

    /// Runs one frame, with this key newly down if there is one.
    fn frame(&mut self, key: Option<KeyCode>) {
        let mut keys = self.app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        if let Some(key) = key {
            keys.press(key);
        }
        self.app.update();
        self.app
            .world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
    }

    /// Runs one frame in which the player presses an item's place.
    fn press_slot(&mut self, slot: i32) {
        let place = self
            .app
            .world_mut()
            .spawn((Button, SlotButton(InventorySlot(slot))))
            .id();
        crate::clicks::testing::press(&mut self.app, Some(place));
        crate::clicks::testing::release(&mut self.app, None);
        self.app.world_mut().despawn(place);
    }

    fn sent(&self) -> Vec<ClientCommand> {
        self.sent.try_iter().collect()
    }

    fn said(&self) -> Vec<String> {
        self.app
            .world()
            .resource::<ChatState>()
            .history
            .lines(eq_client_core::chat::ChatTab::All)
            .iter()
            .map(|(_, line)| line.message.text.clone())
            .collect()
    }

    fn select(&mut self, spawn: u16) {
        self.app
            .world_mut()
            .resource_mut::<OnlineState>()
            .select_target(Some(spawn));
    }

    fn drawn(&mut self, window: WindowId) -> bool {
        let world = self.app.world_mut();
        let mut frames = world.query::<&WindowId>();
        frames.iter(world).any(|id| *id == window)
    }

    /// Whether the window has a frame that takes up room.
    fn lays_out(&mut self, window: WindowId) -> bool {
        let world = self.app.world_mut();
        let mut frames = world.query::<(&WindowId, &Node)>();
        frames
            .iter(world)
            .any(|(id, node)| *id == window && node.display != Display::None)
    }

    fn shows_inventory(&self) -> bool {
        self.app
            .world()
            .resource::<Shown>()
            .is_open(WindowId::Inventory)
    }

    /// The player opens or closes the inventory with its key.
    fn set_inventory(&mut self, open: bool) {
        self.had_inventory = open;
        self.app
            .world_mut()
            .resource_mut::<Shown>()
            .choose(WindowId::Inventory, open);
    }

    /// The player opens the bank of a banker beside them.
    fn bank(&mut self) {
        self.tell(WorldEvent::Spawns(vec![npc(
            BANKER,
            "Synthetic_banker000",
            40,
            SpawnKind::Npc,
        )]));
        self.frame(None);
        self.select(BANKER);
        self.frame(Some(KeyCode::KeyU));
        let shown = self.app.world().resource::<Shown>();
        assert!(shown.is_open(WindowId::Bank));
    }

    /// Another character, or an NPC, answers a trade.
    fn exchange(&mut self, with: u16) {
        self.app
            .world_mut()
            .resource_mut::<OnlineState>()
            .offer_trade(with);
        self.frame(None);
        assert_eq!(self.shows_inventory(), self.had_inventory, "no answer yet");
        self.tell(WorldEvent::Exchange(ExchangeUpdate::Opened {
            with: with.into(),
        }));
        self.frame(None);
    }

    /// The windows drawn are the ones the world has open, and only those,
    /// with the inventory beside them.
    fn agrees(&mut self, when: &str) {
        let world = self.app.world().resource::<OnlineState>().world();
        let loot = world.loot().is_some_and(|loot| loot.granted);
        let shop = world.merchant().is_some();
        assert_eq!(self.drawn(WindowId::Loot), loot, "loot window {when}");
        assert_eq!(
            self.drawn(WindowId::Merchant),
            shop,
            "merchant window {when}"
        );
        assert_eq!(
            self.shows_inventory(),
            loot || shop || self.had_inventory,
            "inventory {when}"
        );
    }

    /// The player loots the corpse and the server lists it.
    fn loot(&mut self) {
        self.select(CORPSE);
        self.frame(Some(KeyCode::KeyL));
        assert!(matches!(
            self.sent()[..],
            [ClientCommand::Looting(Stamped {
                command: LootCommand::Open { corpse_id: CORPSE },
                ..
            })]
        ));
        self.tell(WorldEvent::Loot(LootUpdate::Opened {
            response: LootResponse::Normal,
            coins: eq_client_core::Coins::default(),
        }));
        self.tell(WorldEvent::Loot(LootUpdate::Item {
            place: 0,
            item: Box::new(crate::preview::items().remove(0)),
        }));
        self.tell(WorldEvent::Loot(LootUpdate::Listed { corpse_id: CORPSE }));
        self.frame(None);
        self.agrees("once granted");
        assert!(self.drawn(WindowId::Loot));
    }

    fn opened(&self, merchant_id: u16, accepted: bool) {
        self.tell(WorldEvent::Merchant(MerchantUpdate::Opened {
            merchant_id,
            accepted,
            rate: 1.0,
        }));
        if accepted {
            let mut item = crate::preview::items().remove(0);
            item.details.price = Some(10);
            self.tell(WorldEvent::Merchant(MerchantUpdate::Item(Box::new(
                MerchantItem {
                    slot: 3,
                    price: 10,
                    quantity: 0,
                    item,
                },
            ))));
        }
    }

    /// The player asks the merchant to trade and the server opens the shop.
    fn shop(&mut self) {
        self.select(MERCHANT);
        self.frame(Some(KeyCode::KeyU));
        assert!(matches!(
            self.sent()[..],
            [ClientCommand::Merchant(Stamped {
                command: MerchantCommand::Shop {
                    merchant_id: MERCHANT,
                    open: true,
                    ..
                },
                ..
            })]
        ));
        self.opened(MERCHANT, true);
        self.frame(None);
        self.agrees("once open");
        assert!(self.drawn(WindowId::Merchant));
    }
}

/// Whether these commands are one item picked up from this place.
fn picks_up(sent: &[ClientCommand], from: i32) -> bool {
    matches!(
        sent,
        [ClientCommand::Inventory(Stamped {
            command: InventoryCommand::Move(request),
            ..
        })] if request.from == InventorySlot(from) && request.to == InventorySlot::CURSOR
    )
}

/// A single item, no stack and no bag, so a press picks it up at once.
fn single(slot: i32) -> InventoryItem {
    let mut item = crate::preview::items()
        .into_iter()
        .find(|item| item.stack_count.is_none() && item.bag_slots == 0)
        .expect("the preview has a single item");
    item.slot = InventorySlot(slot);
    item
}

fn attacks(sent: &[ClientCommand]) -> Vec<(u64, bool)> {
    sent.iter()
        .filter_map(|command| match command {
            ClientCommand::Combat(Stamped {
                stamp,
                command: CombatCommand::AutoAttack { enabled },
            }) => Some((stamp.session_id, *enabled)),
            _ => None,
        })
        .collect()
}

#[test]
fn every_way_the_world_ends_a_loot_or_a_shop_takes_its_window_away_in_that_frame() {
    let death = || {
        WorldUpdate::Game(WorldEvent::Death(eq_client_core::Death {
            spawn_id: PLAYER.into(),
            killer_id: 0,
            corpse_id: PLAYER.into(),
            bind_zone_id: 0,
            corpse_name: None,
        }))
    };
    let endings: [(&str, WorldUpdate); 9] = [
        (
            "after the corpse closed",
            WorldUpdate::Game(WorldEvent::Loot(LootUpdate::Closed)),
        ),
        (
            "after the corpse was refused",
            WorldUpdate::Game(WorldEvent::Loot(LootUpdate::Opened {
                response: LootResponse::SomeoneElse,
                coins: eq_client_core::Coins::default(),
            })),
        ),
        (
            "after the shop closed",
            WorldUpdate::Game(WorldEvent::Merchant(MerchantUpdate::Closed)),
        ),
        (
            "after the shop was refused",
            WorldUpdate::Game(WorldEvent::Merchant(MerchantUpdate::Opened {
                merchant_id: MERCHANT,
                accepted: false,
                rate: 1.0,
            })),
        ),
        ("after dying", death()),
        ("while zoning", WorldUpdate::Connection(Link::Zoning)),
        ("in the next zone", arrival(2)),
        (
            "after camping",
            WorldUpdate::Game(WorldEvent::Camp(CampStatus::Camped)),
        ),
        (
            "after the session ended",
            WorldUpdate::Connection(Link::Ended),
        ),
    ];
    for (when, ending) in endings {
        let mut host = Host::new();
        host.loot();
        host.shop();
        host.news.send(ending).unwrap();
        host.frame(None);
        host.agrees(when);
        host.frame(None);
        host.agrees(when);
        assert!(host.sent().is_empty(), "nothing is sent {when}");
    }
}

const PLAYER_ASKED: u16 = 50;

/// Each window the inventory opens with, how the player gets it open, and
/// what ends it.
type Beside = (&'static str, fn(&mut Host), WorldEvent);

fn beside_the_inventory() -> [Beside; 6] {
    let walked_off = || {
        testing::motion_sent(
            1,
            std::time::Instant::now(),
            WorldPosition {
                x: 400.0,
                ..WorldPosition::default()
            },
            None,
        )
    };
    [
        ("a corpse", Host::loot, WorldEvent::Loot(LootUpdate::Closed)),
        (
            "a merchant",
            Host::shop,
            WorldEvent::Merchant(MerchantUpdate::Closed),
        ),
        ("the bank", Host::bank, walked_off()),
        (
            "the bank whose banker goes",
            Host::bank,
            WorldEvent::Despawn(BANKER),
        ),
        (
            "a give to an NPC",
            |host| host.exchange(MERCHANT),
            WorldEvent::Exchange(ExchangeUpdate::Finished),
        ),
        (
            "a trade another player asked for",
            |host| {
                host.tell(WorldEvent::Exchange(ExchangeUpdate::Taken {
                    from: PLAYER_ASKED.into(),
                }));
                host.frame(None);
            },
            WorldEvent::Exchange(ExchangeUpdate::Finished),
        ),
    ]
}

#[test]
fn the_inventory_opens_and_closes_with_the_windows_items_move_through() {
    for (what, open, end) in beside_the_inventory() {
        // Closed before, it closes with them, unless the player already has.
        for closes_it in [false, true] {
            let mut host = Host::new();
            assert!(!host.shows_inventory());
            open(&mut host);
            assert!(host.shows_inventory(), "{what}");
            // Both are laid out together, so one takes its place beside the
            // other before the player sees either.
            assert!(host.lays_out(WindowId::Inventory), "{what}: in that frame");
            if closes_it {
                host.set_inventory(false);
                host.frame(None);
                assert!(!host.shows_inventory(), "{what}: it stays closed");
            }
            host.tell(end.clone());
            host.frame(None);
            assert!(!host.shows_inventory(), "{what}");
            // The next one opens it afresh.
            host.loot();
        }
    }
    for (what, open, end) in beside_the_inventory() {
        // Open before, it stays.
        let mut host = Host::new();
        host.set_inventory(true);
        open(&mut host);
        assert!(host.shows_inventory(), "{what}");
        host.tell(end);
        host.frame(None);
        assert!(host.shows_inventory(), "{what}");
    }
}

/// With one of those windows opening before another is gone, the inventory
/// stays for the second and goes with it.
#[test]
fn the_inventory_stays_while_one_window_gives_way_to_another() {
    for had_it_open in [false, true] {
        let mut host = Host::new();
        host.set_inventory(had_it_open);
        host.loot();
        host.shop();
        host.tell(WorldEvent::Loot(LootUpdate::Closed));
        host.frame(None);
        assert!(host.shows_inventory());
        // In one frame the shop closes and a player's trade opens.
        host.tell(WorldEvent::Merchant(MerchantUpdate::Closed));
        host.tell(WorldEvent::Exchange(ExchangeUpdate::Taken {
            from: PLAYER_ASKED.into(),
        }));
        host.frame(None);
        assert!(host.shows_inventory());
        host.tell(WorldEvent::Exchange(ExchangeUpdate::Finished));
        host.frame(None);
        assert_eq!(host.shows_inventory(), had_it_open);
    }
}

/// Escape closes the front window first, so each of those windows goes before
/// the inventory it brought, however often it opens.
#[test]
fn a_window_opens_in_front_of_the_inventory_it_brings() {
    for (had, (what, open, end)) in [false, true]
        .into_iter()
        .flat_map(|had| beside_the_inventory().map(|beside| (had, beside)))
    {
        let mut host = Host::new();
        host.set_inventory(had);
        for time in 1..=3 {
            open(&mut host);
            host.frame(None);
            let stack = host.app.world().resource::<crate::windows::Stack>();
            let front = stack.front_to_back().next().unwrap();
            assert!(front != WindowId::Inventory, "{what}, time {time}");
            host.tell(end.clone());
            host.tell(testing::motion_sent(
                1,
                std::time::Instant::now(),
                WorldPosition {
                    x: 400.0,
                    ..WorldPosition::default()
                },
                None,
            ));
            host.frame(None);
            host.frame(None);
            assert_eq!(host.shows_inventory(), had, "{what}, time {time}");
            host.tell(testing::motion_sent(
                1,
                std::time::Instant::now(),
                WorldPosition::default(),
                None,
            ));
            host.frame(None);
        }
    }
}

/// A corpse the server doesn't let the player loot brings nothing.
#[test]
fn the_inventory_waits_until_the_server_lets_the_player_loot() {
    let mut host = Host::new();
    host.select(CORPSE);
    host.frame(Some(KeyCode::KeyL));
    host.frame(None);
    assert!(!host.shows_inventory(), "asked for");
    host.tell(WorldEvent::Loot(LootUpdate::Opened {
        response: LootResponse::SomeoneElse,
        coins: eq_client_core::Coins::default(),
    }));
    host.frame(None);
    assert!(!host.shows_inventory(), "refused");
}

#[test]
fn the_loot_key_in_the_frame_the_corpse_closes_finds_no_window_to_end() {
    let mut host = Host::new();
    host.loot();
    host.tell(WorldEvent::Loot(LootUpdate::Closed));
    // The native close clears the target, so the key asks for one; it sends
    // no end for a window the server already closed.
    host.frame(Some(KeyCode::KeyL));
    assert_eq!(host.sent(), []);
    assert_eq!(
        host.said().last().map(String::as_str),
        Some("Target a corpse to loot it.")
    );
    host.loot();
    // The key on an open window ends it instead.
    host.frame(Some(KeyCode::KeyL));
    assert!(matches!(
        host.sent()[..],
        [ClientCommand::Looting(Stamped {
            command: LootCommand::End { corpse_id: CORPSE },
            ..
        })]
    ));
    host.agrees("after ending it");
}

#[test]
fn the_trade_key_in_the_frame_the_shop_closes_asks_for_it_again() {
    let mut host = Host::new();
    host.shop();
    host.tell(WorldEvent::Merchant(MerchantUpdate::Closed));
    host.frame(Some(KeyCode::KeyU));
    let sent = host.sent();
    assert!(
        matches!(
            sent[..],
            [ClientCommand::Merchant(Stamped {
                command: MerchantCommand::Shop {
                    merchant_id: MERCHANT,
                    open: true,
                    ..
                },
                ..
            })]
        ),
        "{sent:?}"
    );
    // The key on an open window ends it instead.
    host.opened(MERCHANT, true);
    host.frame(None);
    host.frame(Some(KeyCode::KeyU));
    assert!(matches!(
        host.sent()[..],
        [ClientCommand::Merchant(Stamped {
            command: MerchantCommand::Shop {
                merchant_id: MERCHANT,
                open: false,
                ..
            },
            ..
        })]
    ));
    host.agrees("after ending it");
}

/// The player presses what is on the screen, and the merchant window they
/// see is the last frame's: a press as the shop closes was a choice of what
/// to sell, never a pick-up.
#[test]
fn a_press_on_a_carried_item_means_what_the_window_on_the_screen_says() {
    let mut host = Host::new();
    host.shop();
    // The shop is open and drawn: the press chooses what to sell.
    host.press_slot(CARRIED);
    assert_eq!(host.sent(), []);
    // The shop closes in the press's own frame, still on the screen.
    host.tell(WorldEvent::Merchant(MerchantUpdate::Closed));
    host.press_slot(CARRIED);
    let sent = host.sent();
    assert!(sent.is_empty(), "{sent:?}");
    // The window is gone: the press picks the item up.
    host.press_slot(CARRIED);
    let sent = host.sent();
    assert!(picks_up(&sent, CARRIED), "{sent:?}");

    // The shop opens in the press's own frame, not yet on the screen.
    let mut host = Host::new();
    host.opened(MERCHANT, true);
    host.press_slot(CARRIED);
    let sent = host.sent();
    assert!(picks_up(&sent, CARRIED), "{sent:?}");
}

#[test]
fn the_bank_closes_in_the_frame_that_takes_the_player_out_of_the_bankers_reach() {
    let stepped = |x: f32| {
        testing::motion_sent(
            1,
            std::time::Instant::now(),
            WorldPosition {
                x,
                ..WorldPosition::default()
            },
            None,
        )
    };
    let placed = |x: f32| WorldEvent::Position {
        spawn_id: PLAYER,
        position: WorldPosition {
            x,
            ..WorldPosition::default()
        },
        velocity: [0.0; 3],
        forward: 0.0,
        turn: 0.0,
    };
    let leaving: [(&str, WorldEvent); 4] = [
        ("walking away", stepped(400.0)),
        ("being moved away", placed(400.0)),
        ("the banker going", WorldEvent::Despawn(BANKER)),
        (
            "dying",
            WorldEvent::Death(eq_client_core::Death {
                spawn_id: PLAYER.into(),
                killer_id: 0,
                corpse_id: PLAYER.into(),
                bind_zone_id: 0,
                corpse_name: None,
            }),
        ),
    ];
    for (how, news) in leaving {
        let mut host = Host::new();
        // No banker yet: the place is view only.
        host.press_slot(BANKED);
        assert_eq!(host.sent(), []);
        // A banker in reach opens the bank in the frame their spawn arrives,
        // and the step that keeps the player in reach leaves it open.
        host.tell(WorldEvent::Spawns(vec![npc(
            BANKER,
            "Synthetic_banker000",
            40,
            SpawnKind::Npc,
        )]));
        host.tell(stepped(1.0));
        host.frame(None);
        // The frame that takes the player away already refuses the press.
        host.tell(news);
        host.press_slot(BANKED);
        let sent = host.sent();
        assert!(sent.is_empty(), "{how}: {sent:?}");
    }
    // Unmoved, the same press withdraws the item, in the banker's own frame.
    let mut host = Host::new();
    host.tell(WorldEvent::Spawns(vec![npc(
        BANKER,
        "Synthetic_banker000",
        40,
        SpawnKind::Npc,
    )]));
    host.press_slot(BANKED);
    let sent = host.sent();
    assert!(picks_up(&sent, BANKED), "{sent:?}");
}

/// The last toggle that left outlives the zone, the camp and the login, and
/// the first frame in play sends the off without a word.
#[test]
fn an_attack_left_on_is_sent_off_quietly_in_the_first_frame_in_play() {
    let ways: [(&str, Vec<WorldUpdate>, bool); 4] = [
        (
            "a zone change",
            vec![WorldUpdate::Connection(Link::Zoning)],
            false,
        ),
        (
            "a camp",
            vec![WorldUpdate::Game(WorldEvent::Camp(CampStatus::Camped))],
            false,
        ),
        (
            "a session's end",
            vec![WorldUpdate::Connection(Link::Ended)],
            false,
        ),
        (
            "a new login",
            vec![
                WorldUpdate::Game(WorldEvent::Camp(CampStatus::Camped)),
                WorldUpdate::Connection(Link::Ended),
            ],
            true,
        ),
    ];
    for (how, leaving, login) in ways {
        let mut host = Host::new();
        host.select(MERCHANT);
        host.frame(Some(KeyCode::KeyA));
        assert_eq!(attacks(&host.sent()), [(1, true)], "{how}");
        for update in leaving {
            host.news.send(update).unwrap();
        }
        host.frame(None);
        let _ = host.sent();
        host.frame(None);
        assert_eq!(attacks(&host.sent()), [], "{how}: not in play");
        if login {
            // What the front end does as it starts another session.
            host.app.world_mut().resource_mut::<OnlineState>().restart();
            host.frame(None);
        }
        host.news.send(arrival(2)).unwrap();
        host.news
            .send(WorldUpdate::Connection(Link::Connected))
            .unwrap();
        host.frame(None);
        assert_eq!(attacks(&host.sent()), [(2, false)], "{how}: first in play");
        host.frame(None);
        assert_eq!(attacks(&host.sent()), [], "{how}: once");
        // The program's off line; the on line said the first toggle.
        let said = host.said();
        assert!(said.contains(&"Server message 12370".to_owned()));
        assert!(!said.contains(&"Server message 12371".to_owned()), "{how}");
        // Attack is off: the key turns it on.
        host.select(PLAYER);
        host.frame(None);
        host.tell(WorldEvent::Spawns(vec![npc(
            MERCHANT,
            "Synthetic_merchant000",
            41,
            SpawnKind::Npc,
        )]));
        host.frame(None);
        host.select(MERCHANT);
        host.frame(Some(KeyCode::KeyA));
        assert_eq!(attacks(&host.sent()), [(2, true)], "{how}: on again");
    }
}
