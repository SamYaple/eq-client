//! Synthetic skin controls through the normal click, window and refusal paths.
use super::*;
use crate::{
    give,
    online::{OnlineState, testing},
    outbox::Outbox,
    windows::Shown,
};
use bevy::ecs::system::RunSystemOnce;
use eq_client_core::{
    ClientCommand, SpawnKind, WorldEvent, WorldUpdate,
    exchange::{ExchangeUpdate, TradeAnswer, TradeCommand},
    stamp::{Admitted, Stamped},
};
use std::sync::{Mutex, mpsc};

const XML: &str = r#"<XML>
<Button item="Accept"><ScreenID>TRDW_Trade_Button</ScreenID><Size><CX>70</CX><CY>25</CY></Size><Text>Trade</Text></Button>
<Button item="Cancel"><ScreenID>TRDW_Cancel_Button</ScreenID><Size><CX>70</CX><CY>25</CY></Size><Text>Cancel</Text></Button>
<Screen item="SyntheticTrade"><Size><CX>200</CX><CY>100</CY></Size><Pieces>Accept</Pieces><Pieces>Cancel</Pieces></Screen>
</XML>"#;

fn draw_trade(mut commands: Commands, mut art: crate::sheets::Art) {
    let mut screen = eq_client_assets::sidl::Library::parse("<XML/>", "<XML/>")
        .unwrap()
        .screen(XML, "SyntheticTrade")
        .unwrap();
    for (_, element) in &mut screen.pieces {
        if let Element::Button(button) = element {
            let piece = |x| {
                Some(Piece {
                    texture: "trade.tga".into(),
                    x,
                    y: 0,
                    width: 1,
                    height: 1,
                })
            };
            button.look.normal = piece(0);
            button.look.pressed = piece(1);
        }
    }
    commands.spawn(Node::default()).with_children(|parent| {
        tree::draw(
            parent,
            &screen,
            &mut art,
            &Context {
                owner: crate::window_skins::owner(WindowId::Trade),
                depth: 0,
                tab_frame: None,
            },
        );
    });
}

struct Host {
    app: App,
    sent: mpsc::Receiver<ClientCommand>,
    news: mpsc::Sender<WorldUpdate>,
    accept: Entity,
    cancel: Entity,
}

impl Host {
    fn new() -> Self {
        let mut app = crate::testing::app();
        // Art requires a configured root even for cached synthetic sheets;
        // every texture used below is injected, with no installed files.
        app.world_mut()
            .resource_mut::<crate::ViewerSettings>()
            .0
            .eq_directory = Some(std::path::PathBuf::from("synthetic-trade-fixture"));
        crate::sheets::testing::sheet(&mut app, "trade.tga", image::RgbaImage::new(2, 1));
        let mut online = OnlineState::new(true);
        testing::generation(&mut online, eq_client_core::GameDialect::Titanium);
        testing::admit(&mut online, 1, testing::player(7));
        let mut peer = testing::pet(50, 0);
        peer.kind = SpawnKind::Player;
        peer.name = "Peer".into();
        testing::spawns(&mut online, vec![peer]);
        testing::news(
            &mut online,
            [WorldEvent::Exchange(ExchangeUpdate::Taken { from: 50 })],
        );
        let (tx, sent) = mpsc::sync_channel(8);
        let (news, updates) = mpsc::channel();
        app.insert_resource(online)
            .insert_resource(Outbox::new(Some(tx)))
            .insert_resource(crate::online::Updates(Mutex::new(Some(updates))))
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<Assets<bevy::mesh::skinning::SkinnedMeshInverseBindposes>>()
            .init_resource::<crate::button_trace::Drawn>()
            .add_systems(Startup, draw_trade)
            .add_systems(
                Update,
                (
                    crate::online::receive,
                    give::buttons,
                    close,
                    give::window,
                    stand,
                    buttons,
                    crate::chat::refusals::show,
                )
                    .chain(),
            );
        app.update();
        let mut controls = app.world_mut().query::<(Entity, &SkinId)>();
        let accept = controls
            .iter(app.world())
            .find(|(_, id)| id.id == "TRDW_Trade_Button")
            .unwrap()
            .0;
        let cancel = controls
            .iter(app.world())
            .find(|(_, id)| id.id == "TRDW_Cancel_Button")
            .unwrap()
            .0;
        assert!(app.world().get::<give::GiveButton>(accept).is_some());
        assert!(app.world().get::<Closes>(accept).is_none());
        assert!(app.world().get::<SkinButton>(accept).is_some());
        Self {
            app,
            sent,
            news,
            accept,
            cancel,
        }
    }
    fn hear(&mut self, event: WorldEvent) {
        self.news.send(WorldUpdate::Game(event)).unwrap();
        self.app.update();
    }
    fn click(&mut self) {
        crate::clicks::testing::click(&mut self.app, self.accept);
    }
    fn open(&self) -> bool {
        self.app
            .world()
            .resource::<Shown>()
            .is_open(WindowId::Trade)
    }
    fn on(&self) -> bool {
        self.app
            .world()
            .resource::<crate::button_trace::Drawn>()
            .is_on(self.accept)
            .unwrap()
    }
    fn names(&self, mine: bool, theirs: bool) {
        let world = self.app.world().resource::<OnlineState>().world();
        for (side, accepted) in [(give::Side::Mine, mine), (give::Side::Theirs, theirs)] {
            assert_eq!(
                give::ink(world, side),
                if accepted {
                    Color::srgb(0.0, 1.0, 0.0)
                } else {
                    Color::srgb(1.0, 0.0, 0.0)
                }
            );
        }
    }
    fn artwork(&self, x: f32) {
        assert_eq!(
            self.app.world().get::<ImageNode>(self.accept).unwrap().rect,
            Some(Rect::new(x, 0.0, x + 1.0, 1.0))
        );
    }
    fn ready(&mut self) {
        self.click();
        assert!(matches!(
            self.sent.try_recv(),
            Ok(ClientCommand::Trade(Stamped {
                command: TradeCommand::Accept,
                ..
            }))
        ));
        self.hear(WorldEvent::Exchange(ExchangeUpdate::Accepted { by: 50 }));
        assert!(self.exchange().given && self.exchange().partner_accepted);
    }
    fn exchange(&self) -> &eq_client_core::world::Exchange {
        self.app
            .world()
            .resource::<OnlineState>()
            .world()
            .exchange()
            .unwrap()
    }
}

#[test]
fn player_trade_skin_accept_stays_open_across_partner_updates_and_coin_resets() {
    for (distance, hidden) in [(0.0, false), (21.0, false), (1000.0, true)] {
        let mut host = Host::new();
        let mut peer = testing::pet(50, 0);
        peer.kind = SpawnKind::Player;
        peer.position.x = distance;
        peer.invisible = hidden;
        host.hear(WorldEvent::Spawns(vec![peer]));
        assert!(host.open());
        assert!(host.sent.try_recv().is_err());
        host.names(false, false);
        host.artwork(0.0);
        crate::clicks::testing::press(&mut host.app, Some(host.accept));
        host.artwork(1.0);
        assert!(host.sent.try_recv().is_err());
        crate::clicks::testing::release(&mut host.app, Some(host.accept));
        host.app.update();
        assert!(matches!(
            host.sent.try_recv(),
            Ok(ClientCommand::Trade(Stamped {
                command: TradeCommand::Accept,
                ..
            }))
        ));
        assert!(
            host.sent.try_recv().is_err(),
            "accept must never also cancel"
        );
        assert!(host.open() && host.exchange().given && !host.on());
        host.artwork(0.0);
        host.names(true, false);
        host.click();
        assert!(
            host.sent.try_recv().is_err(),
            "an already accepted click is silent"
        );
        assert!(host.app.world().get::<Greyed>(host.accept).is_none());
        let lines = host
            .app
            .world()
            .resource::<crate::chat::ChatState>()
            .history
            .lines(eq_client_core::chat::ChatTab::All)
            .len();
        host.hear(WorldEvent::Exchange(ExchangeUpdate::Accepted { by: 50 }));
        host.names(true, true);
        assert_eq!(
            host.app
                .world()
                .resource::<crate::chat::ChatState>()
                .history
                .lines(eq_client_core::chat::ChatTab::All)
                .len(),
            lines
        );
        host.hear(WorldEvent::Exchange(ExchangeUpdate::Coins {
            coin: eq_client_core::money::Coin::Gold,
            amount: 2,
        }));
        assert!(
            host.open()
                && !host.exchange().given
                && !host.exchange().partner_accepted
                && !host.on()
        );
        assert!(host.sent.try_recv().is_err());
        host.names(false, false);
        host.click();
        assert!(matches!(
            host.sent.try_recv(),
            Ok(ClientCommand::Trade(Stamped {
                command: TradeCommand::Accept,
                ..
            }))
        ));
    }
}

#[test]
fn trade_skin_cancel_and_server_refusal_still_close_without_extra_cancels() {
    let mut host = Host::new();
    host.click();
    let _ = host.sent.try_recv().unwrap();
    host.hear(WorldEvent::TradeAnswer(Admitted {
        session_id: 1,
        event: TradeAnswer::Refused {
            reason: "Synthetic server refusal".into(),
        },
    }));
    assert!(!host.open());
    assert!(host.sent.try_recv().is_err());
    assert!(
        host.app
            .world()
            .resource::<crate::chat::ChatState>()
            .history
            .lines(eq_client_core::chat::ChatTab::System)
            .into_iter()
            .any(|(_, line)| line.message.text.contains("Synthetic server refusal"))
    );
    let mut host = Host::new();
    crate::clicks::testing::click(&mut host.app, host.cancel);
    assert!(matches!(
        host.sent.try_recv(),
        Ok(ClientCommand::Trade(Stamped {
            command: TradeCommand::Cancel,
            ..
        }))
    ));
    assert!(!host.open());
    assert!(host.sent.try_recv().is_err());
}

#[test]
fn refused_trade_click_stays_open_unaccepted_and_reports_the_outbox_refusal() {
    let mut host = Host::new();
    host.app.insert_resource(Outbox::new(None));
    host.click();
    assert!(host.open() && !host.exchange().given && !host.on());
    assert!(host.sent.try_recv().is_err());
    assert!(
        host.app
            .world()
            .resource::<crate::chat::ChatState>()
            .history
            .lines(eq_client_core::chat::ChatTab::System)
            .into_iter()
            .any(|(_, line)| line.message.text == crate::outbox::Refusal::Offline.text())
    );
}

#[test]
fn trade_content_and_zero_reset_both_names_but_only_partner_items_speak() {
    use eq_client_core::{
        Coins,
        inventory::{InventorySlot, InventoryUpdate},
    };
    let mut host = Host::new();
    host.app
        .insert_resource(crate::hud::messages::Messages::parse(
            "EQST0002\n0 0\n9028 %1 has offered you a %2.\n",
        ));
    let mut item = crate::preview::items().remove(0);
    item.details.name = "Synthetic item".into();
    item.slot = InventorySlot(3000);
    let mut moved = item.clone();
    moved.slot = InventorySlot(3001);
    let own_elsewhere = WorldEvent::CoinsElsewhere {
        cursor: Coins::default(),
        bank: Coins::default(),
        given: Coins {
            gold: 2,
            ..Coins::default()
        },
        offered: Coins::default(),
    };
    for event in [
        WorldEvent::Exchange(ExchangeUpdate::Offered {
            index: 0,
            item: Box::new(item.clone()),
        }),
        WorldEvent::Exchange(ExchangeUpdate::Withdrawn { index: 0 }),
        WorldEvent::Inventory(InventoryUpdate::Snapshot(vec![item])),
        WorldEvent::Inventory(InventoryUpdate::Snapshot(vec![moved])),
        WorldEvent::Inventory(InventoryUpdate::Snapshot(Vec::new())),
        own_elsewhere,
        WorldEvent::Exchange(ExchangeUpdate::AcceptsReset),
    ] {
        host.ready();
        host.hear(event);
        assert!(host.open() && !host.exchange().given && !host.exchange().partner_accepted);
        host.names(false, false);
        assert!(!host.on());
    }
    let history = &host
        .app
        .world()
        .resource::<crate::chat::ChatState>()
        .history;
    let rows = history.lines(eq_client_core::chat::ChatTab::All);
    assert_eq!(rows.len(), 1);
    let (_, line) = rows.first().unwrap();
    assert_eq!(line.message.text, "Peer has offered you a Synthetic item.");
    assert_eq!(line.message_type, Some(10));
    assert_eq!(line.source, eq_client_core::chat::Source::Official);
}

#[test]
fn own_queued_coins_clear_readiness_without_changing_custody_or_other_dialects() {
    use eq_client_core::{
        GameDialect,
        money::{Coin, CoinPlace, CoinTransfer},
    };
    for generation in [GameDialect::Titanium, GameDialect::EqMac, GameDialect::Rof2] {
        for connected in [false, true] {
            let mut host = Host::new();
            host.ready();
            testing::generation(
                &mut host.app.world_mut().resource_mut::<OnlineState>(),
                generation,
            );
            let before = host
                .app
                .world()
                .resource::<OnlineState>()
                .world()
                .coins_in(CoinPlace::Trade);
            host.app
                .world_mut()
                .resource_scope(|world, mut online: Mut<OnlineState>| {
                    let offline = Outbox::new(None);
                    let outbox = if connected {
                        world.resource::<Outbox>()
                    } else {
                        &offline
                    };
                    crate::coins::send(
                        CoinTransfer {
                            from: CoinPlace::Cursor,
                            to: CoinPlace::Trade,
                            coin: Coin::Gold,
                            into: Coin::Gold,
                            amount: 2,
                        },
                        &mut online,
                        outbox,
                    );
                });
            let retained = !connected || generation != GameDialect::Titanium;
            assert_eq!(
                (host.exchange().given, host.exchange().partner_accepted),
                (retained, retained)
            );
            assert_eq!(
                host.app
                    .world()
                    .resource::<OnlineState>()
                    .world()
                    .coins_in(CoinPlace::Trade),
                before
            );
            assert_eq!(host.sent.try_recv().is_ok(), connected);
            assert!(host.open());
        }
    }
}

/// A coin count stands in the middle of its button, as the original draws
/// any button's words, in a skin that paints its coins into the window and in
/// one that draws them on the buttons.
#[test]
fn coin_counts_stand_in_the_middle_of_their_buttons() {
    for (window, id) in [
        (WindowId::Trade, "TRDW_MyMoney0"),
        (WindowId::Trade, "TRDW_HisMoney1"),
        (WindowId::Give, "GVW_MyMoney2"),
        (WindowId::Bank, "BW_Money3"),
        (WindowId::Inventory, "IW_Money0"),
    ] {
        let mut app = crate::testing::app();
        let xml = format!(
            "<XML><Button item=\"Coins\"><ScreenID>{id}</ScreenID>\
             <Size><CX>70</CX><CY>18</CY></Size><Text>60000</Text></Button>\
             <Screen item=\"Example\"><Size><CX>200</CX><CY>100</CY></Size>\
             <Pieces>Coins</Pieces></Screen></XML>"
        );
        let screen = eq_client_assets::sidl::Library::parse("<XML/>", "<XML/>")
            .unwrap()
            .screen(&xml, "Example")
            .unwrap();
        app.world_mut()
            .run_system_once(move |mut commands: Commands, mut art: crate::sheets::Art| {
                commands.spawn(Node::default()).with_children(|parent| {
                    tree::draw(
                        parent,
                        &screen,
                        &mut art,
                        &Context {
                            owner: crate::window_skins::owner(window),
                            depth: 0,
                            tab_frame: None,
                        },
                    );
                });
            })
            .unwrap();
        let world = app.world_mut();
        let counts: Vec<_> = world
            .query_filtered::<&ChildOf, With<Shows>>()
            .iter(world)
            .map(ChildOf::parent)
            .collect();
        let [count] = counts[..] else {
            panic!("{id}: one count, not {}", counts.len());
        };
        let node = world.get::<Node>(count).unwrap();
        assert_eq!((node.left, node.top), (px(0), px(0)), "{id}");
        assert_eq!((node.width, node.height), (px(70), px(18)), "{id}");
        assert_eq!(
            (node.justify_content, node.align_items),
            (JustifyContent::Center, AlignItems::Center),
            "{id}"
        );
    }
}
