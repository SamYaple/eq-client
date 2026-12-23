use super::*;
use crate::{
    online::{OnlineState, testing},
    windows::{Shown, WindowId},
};
use bevy::prelude::*;
use eq_client_core::abilities::SkillCommand;
use eq_client_core::merchant::MerchantCommand;
use eq_client_core::services::{BANKER_CLASS, MERCHANT_CLASS};
use eq_client_core::{SpawnState, WorldEvent};
use eq_client_core::{loot::LootCommand, stamp::Stamp, stamp::Stamped};
use std::sync::mpsc::{self, Receiver};

fn actor(class: Option<u8>, distance: f32) -> SpawnState {
    let mut actor = testing::pet(8, 7);
    actor.pet_owner = None;
    actor.class = class;
    actor.position.x = distance;
    actor
}

fn app(actor: SpawnState, without: Option<Capability>) -> (App, Receiver<ClientCommand>) {
    let mut app = crate::testing::app();
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    if let Some(without) = without {
        testing::news(
            &mut online,
            [WorldEvent::Entered {
                capabilities: Capability::ALL
                    .iter()
                    .copied()
                    .filter(|cap| *cap != without)
                    .collect(),
                choices: Vec::new(),
                session_id: 1,
                zone: "test".into(),
                player: Box::new(testing::player(7)),
                far_clip: None,
                server: eq_client_core::server_rules::Server::EqEmu,
                zone_id: 0,
            }],
        );
    }
    testing::connect(&mut online, true);
    testing::spawn_entry(&mut online, 8, actor);
    testing::spawn_entry(&mut online, 9, testing::pet(9, 7));
    online.select_target(Some(9));
    let (tx, rx) = mpsc::sync_channel(8);
    app.insert_resource(online)
        .insert_resource(Outbox::new(Some(tx)))
        .add_systems(Update, super::super::input);
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .installed_client = InstalledClient::EqMac;
    (app, rx)
}

fn queue(app: &mut App) {
    app.world_mut()
        .resource_scope(|world, mut trade: Mut<TradeState>| {
            trade.right_click(world.resource::<OnlineState>().world(), 8);
        });
}

fn unchanged_target(app: &App) {
    assert_eq!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .target()
            .selected,
        Some(9)
    );
}

/// A Titanium app with another player, spawn 8, `distance` away.
fn titanium_player(distance: f32) -> (App, Receiver<ClientCommand>) {
    let mut player = actor(Some(1), distance);
    player.kind = SpawnKind::Player;
    player.name = "Friend000".into();
    let (mut app, rx) = app(player, None);
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .installed_client = InstalledClient::Titanium;
    (app, rx)
}

fn sent(rx: &Receiver<ClientCommand>) -> Vec<ClientCommand> {
    rx.try_iter().collect()
}

#[test]
fn right_click_on_a_player_considers_then_inspects_within_20_on_titanium() {
    // Within 20: the consider, then the inspect, and no target.
    let (mut near, rx) = titanium_player(19.9);
    queue(&mut near);
    near.update();
    assert!(matches!(
        sent(&rx).as_slice(),
        [
            ClientCommand::Combat(Stamped {
                command: CombatCommand::Consider { target_id: 8, .. },
                ..
            }),
            ClientCommand::Inspect(Stamped {
                stamp: Stamp { session_id: 1, .. },
                command: InspectCommand::Spawn { spawn_id: 8, .. }
            }),
        ]
    ));
    unchanged_target(&near);
    // At 20: the consider, then line 0x305a naming them.
    let (mut far, rx) = titanium_player(20.0);
    queue(&mut far);
    far.update();
    assert!(matches!(
        sent(&rx).as_slice(),
        [ClientCommand::Combat(Stamped {
            command: CombatCommand::Consider { target_id: 8, .. },
            ..
        })]
    ));
    let chat = far.world().resource::<crate::chat::ChatState>();
    let said = format!(
        "{:?}",
        chat.history.lines(eq_client_core::chat::ChatTab::All)
    );
    assert!(
        said.contains("Friend is too far away to inspect."),
        "{said}"
    );
    // An NPC is considered and never inspected.
    let (mut npc, rx) = app(actor(Some(1), 5.0), None);
    npc.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .installed_client = InstalledClient::Titanium;
    queue(&mut npc);
    npc.update();
    assert!(matches!(
        sent(&rx).as_slice(),
        [ClientCommand::Combat(Stamped {
            command: CombatCommand::Consider { target_id: 8, .. },
            ..
        })]
    ));
}

#[test]
fn right_click_on_the_player_themself_inspects_without_a_consider() {
    let (mut app, rx) = titanium_player(50.0);
    app.world_mut()
        .resource_scope(|world, mut trade: Mut<TradeState>| {
            trade.right_click(world.resource::<OnlineState>().world(), 7);
        });
    app.update();
    assert!(matches!(
        sent(&rx).as_slice(),
        [ClientCommand::Inspect(Stamped {
            command: InspectCommand::Spawn { spawn_id: 7, .. },
            ..
        })]
    ));
}

#[test]
fn inspect_others_off_a_held_item_or_an_unread_program_only_considers() {
    let considered_only = |mut app: App, rx: &Receiver<ClientCommand>| {
        queue(&mut app);
        app.update();
        assert!(matches!(
            sent(rx).as_slice(),
            [ClientCommand::Combat(Stamped {
                command: CombatCommand::Consider { target_id: 8, .. },
                ..
            })]
        ));
    };
    // Inspect Others off.
    let (mut off, rx) = titanium_player(5.0);
    let mut options = crate::options::OptionsState::default();
    options
        .options
        .set(eq_client_core::options::Toggle::InspectOthers, false);
    off.insert_resource(options);
    considered_only(off, &rx);
    // An item on the cursor.
    let (mut held, rx) = titanium_player(5.0);
    let mut item = crate::preview::items().remove(0);
    item.slot = eq_client_core::inventory::InventorySlot::CURSOR;
    testing::inventory(
        &mut held.world_mut().resource_mut::<OnlineState>(),
        eq_client_core::inventory::InventoryUpdate::Snapshot(vec![item]),
    );
    considered_only(held, &rx);
    // The Mac-era program, unread: as before.
    let (mut mac, rx) = titanium_player(5.0);
    mac.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .installed_client = InstalledClient::EqMac;
    considered_only(mac, &rx);
}

#[test]
fn right_click_on_a_boat_asks_piloting_and_considers_nothing_where_boats_are_offered() {
    let boat = || {
        let mut boat = actor(None, 500.0);
        boat.race = BOAT_RACE;
        boat
    };
    // Offered: the piloting request, with no script scope, and no
    // consider or retarget, however far away (read R35 (a), (b), (d)).
    let (mut test, rx) = app(boat(), Some(Capability::Trading));
    queue(&mut test);
    test.update();
    assert!(rx.try_recv().is_err());
    unchanged_target(&test);
    assert_eq!(
        crate::chat::commands::testing::waiting(&test),
        Some(&crate::piloting::Asked::Touched(8))
    );
    // Not offered (P99, EQMac): as before, a consider.
    let (mut test, rx) = app(boat(), Some(Capability::BoatControl));
    queue(&mut test);
    test.update();
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Combat(Stamped {
            command: CombatCommand::Consider { target_id: 8, .. },
            ..
        }))
    ));
    assert_eq!(
        crate::chat::commands::testing::waiting::<crate::piloting::Asked>(&test),
        None
    );
    // Race 502 is not the program's boat branch.
    let mut other = boat();
    other.race = 502;
    let (mut test, rx) = app(other, Some(Capability::Trading));
    queue(&mut test);
    test.update();
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Combat(Stamped {
            command: CombatCommand::Consider { target_id: 8, .. },
            ..
        }))
    ));
}

#[test]
fn right_click_noninteractive_and_unsupported_npcs_considers_without_retargeting() {
    for (class, distance, without) in [
        (Some(1), 500.0, None),
        (None, 10.0, None),
        (Some(MERCHANT_CLASS), 10.0, Some(Capability::Trading)),
    ] {
        let (mut app, rx) = app(actor(class, distance), without);
        queue(&mut app);
        app.update();
        assert!(matches!(
            rx.try_recv(),
            Ok(ClientCommand::Combat(Stamped {
                stamp: Stamp { session_id: 1, .. },
                command: CombatCommand::Consider {
                    own_id: 7,
                    target_id: 8,
                    ..
                }
            }))
        ));
        unchanged_target(&app);
        assert!(!app.world().resource::<Shown>().is_open(WindowId::Bank));
        app.update();
        assert!(rx.try_recv().is_err(), "a click is consumed only once");
    }
}

#[test]
fn right_click_uses_in_reach_interactions_and_considers_beyond_the_existing_boundary() {
    for class in [MERCHANT_CLASS, BANKER_CLASS, 20] {
        let (mut near, rx) = app(actor(Some(class), 20.0), None);
        queue(&mut near);
        near.update();
        match class {
            MERCHANT_CLASS => assert!(matches!(
                rx.try_recv(),
                Ok(ClientCommand::Merchant(Stamped {
                    stamp: Stamp { session_id: 1, .. },
                    command: MerchantCommand::Shop {
                        merchant_id: 8,
                        open: true,
                        ..
                    }
                }))
            )),
            BANKER_CLASS => {
                assert!(near.world().resource::<Shown>().is_open(WindowId::Bank));
                assert!(rx.try_recv().is_err());
            }
            _ => assert!(matches!(
                rx.try_recv(),
                Ok(ClientCommand::Skill(Stamped {
                    stamp: Stamp { session_id: 1, .. },
                    command: SkillCommand::Train {
                        request: eq_client_core::training::TrainingRequest::Open { trainer: 8 },
                        ..
                    }
                }))
            )),
        }
        unchanged_target(&near);
        let (mut far, rx) = app(actor(Some(class), 20.01), None);
        queue(&mut far);
        far.update();
        assert!(matches!(
            rx.try_recv(),
            Ok(ClientCommand::Combat(Stamped {
                command: CombatCommand::Consider { target_id: 8, .. },
                ..
            }))
        ));
        assert!(!far.world().resource::<Shown>().is_open(WindowId::Bank));
        unchanged_target(&far);
    }
}

#[test]
fn script_interact_requests_training_for_the_selected_guildmaster_revision() {
    let (mut app, rx) = app(actor(Some(20), 10.0), None);
    let world = app.world_mut();
    world.resource_scope(|world, mut online: Mut<OnlineState>| {
        online.select_target(Some(8));
        let revision = online.world().spawn(8).unwrap().revision;
        let outbox = world.resource::<Outbox>();
        let mut shown = Shown::default();
        let mut trade = TradeState::default();
        assert!(
            trade
                .script_interact(
                    &mut online,
                    outbox,
                    &mut shown,
                    InstalledClient::Titanium,
                    (1, 8, revision + 1),
                )
                .is_err()
        );
        assert!(rx.try_recv().is_err());
        assert!(
            trade
                .script_interact(
                    &mut online,
                    outbox,
                    &mut shown,
                    InstalledClient::Titanium,
                    (1, 8, revision),
                )
                .is_ok()
        );
    });
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Skill(Stamped {
            stamp: Stamp { session_id: 1, .. },
            command: SkillCommand::Train {
                request: eq_client_core::training::TrainingRequest::Open { trainer: 8 },
                ..
            }
        }))
    ));
}

#[test]
fn right_click_does_not_guess_a_titanium_interaction_radius() {
    let (mut app, rx) = app(actor(Some(MERCHANT_CLASS), 500.0), None);
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .installed_client = InstalledClient::Titanium;
    queue(&mut app);
    app.update();
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Merchant(Stamped {
            command: MerchantCommand::Shop {
                merchant_id: 8,
                open: true,
                ..
            },
            ..
        }))
    ));
    unchanged_target(&app);
}

#[test]
fn right_click_corpse_reuses_the_loot_request() {
    let mut corpse = actor(Some(1), 3.0);
    corpse.kind = SpawnKind::NpcCorpse;
    let (mut app, rx) = app(corpse, None);
    queue(&mut app);
    app.update();
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Looting(Stamped {
            stamp: Stamp { session_id: 1, .. },
            command: LootCommand::Open { corpse_id: 8, .. }
        }))
    ));
    assert!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .loot()
            .is_some()
    );
    unchanged_target(&app);
}

#[test]
fn queued_right_click_does_not_cross_admissions_or_survive_entity_loss() {
    for lost in [0, 1, 2, 3] {
        let (mut app, rx) = app(actor(Some(1), 10.0), None);
        queue(&mut app);
        {
            let mut online = app.world_mut().resource_mut::<OnlineState>();
            match lost {
                0 => {
                    testing::admit(&mut online, 2, testing::player(7));
                    testing::spawn_entry(&mut online, 8, actor(Some(1), 10.0));
                }
                1 => testing::news(&mut online, [WorldEvent::Despawn(8)]),
                2 => {
                    let mut hidden = actor(Some(1), 10.0);
                    hidden.invisible = true;
                    testing::spawn_entry(&mut online, 8, hidden);
                }
                _ => testing::connect(&mut online, false),
            }
        }
        app.update();
        assert!(rx.try_recv().is_err());
        assert!(app.world().resource::<TradeState>().right_clicked.is_none());
        app.update();
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn right_click_consider_keeps_the_normal_combat_capability_guard() {
    let (mut app, rx) = app(actor(Some(1), 10.0), Some(Capability::Combat));
    queue(&mut app);
    app.update();
    assert!(rx.try_recv().is_err());
    unchanged_target(&app);
}

#[test]
fn loot_casting_script_open_never_reports_a_send_when_held() {
    for enabled in [false, true] {
        for pending in [false, true] {
            let mut corpse = actor(Some(1), 3.0);
            corpse.kind = SpawnKind::NpcCorpse;
            let (mut app, rx) = app(corpse, None);
            app.world_mut()
                .resource_scope(|world, mut online: Mut<OnlineState>| {
                    online.select_target(Some(8));
                    testing::casting_options(&mut online, enabled);
                    testing::spell(
                        &mut online,
                        eq_client_core::SpellUpdate::Began {
                            caster_id: 7,
                            spell_id: 42,
                            duration_ms: 10000,
                        },
                    );
                    testing::pending_cast(&mut online, pending.then_some(43));
                    let revision = online.world().spawn(8).unwrap().revision;
                    let result = TradeState::default().script_interact(
                        &mut online,
                        world.resource::<Outbox>(),
                        &mut Shown::default(),
                        InstalledClient::Titanium,
                        (1, 8, revision),
                    );
                    assert_eq!(result.is_ok(), enabled && !pending, "{result:?}");
                });
            let commands = sent(&rx);
            assert_eq!(commands.len(), usize::from(enabled && !pending));
            assert!(commands.iter().all(|command| matches!(
                command,
                ClientCommand::Looting(Stamped {
                    command: LootCommand::Open { corpse_id: 8 },
                    ..
                })
            )));
        }
    }
}

/// One rule says what a spawn opens, so a right click, the direct key and a
/// script's `interact` ask the server for the same thing.
#[test]
fn a_click_a_key_and_a_script_open_the_same_service() {
    use crate::keys::{Act, Chord, testing as keys};
    use eq_client_core::purchases::ADVENTURE_MERCHANT_CLASS;

    fn press(app: &mut App, act: Act) {
        keys::bind(app, act, Chord::key(KeyCode::KeyT));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyT);
        app.update();
    }
    fn script(app: &mut App) {
        app.world_mut()
            .resource_scope(|world, mut online: Mut<OnlineState>| {
                let named = (1, 8, online.world().spawn(8).unwrap().revision);
                world.resource_scope(|world, mut trade: Mut<TradeState>| {
                    world.resource_scope(|world, mut shown: Mut<Shown>| {
                        trade
                            .script_interact(
                                &mut online,
                                world.resource::<Outbox>(),
                                &mut shown,
                                InstalledClient::EqMac,
                                named,
                            )
                            .unwrap();
                    });
                });
            });
    }
    for (kind, class, act) in [
        (SpawnKind::NpcCorpse, 1, Act::Loot),
        (SpawnKind::PlayerCorpse, 1, Act::Loot),
        (SpawnKind::Npc, MERCHANT_CLASS, Act::Trade),
        (SpawnKind::Npc, ADVENTURE_MERCHANT_CLASS, Act::Trade),
        (SpawnKind::Npc, BANKER_CLASS, Act::Trade),
        (SpawnKind::Npc, 20, Act::Trade),
    ] {
        let asked = [0, 1, 2].map(|way| {
            let mut spawn = actor(Some(class), 3.0);
            spawn.kind = kind;
            let (mut app, rx) = app(spawn, None);
            app.world_mut()
                .resource_mut::<OnlineState>()
                .select_target(Some(8));
            match way {
                0 => {
                    queue(&mut app);
                    app.update();
                }
                1 => press(&mut app, act),
                _ => script(&mut app),
            }
            // What was asked, without the moment it was.
            let asked: Vec<_> = sent(&rx)
                .into_iter()
                .map(|command| match command {
                    ClientCommand::Looting(asked) => format!("{:?}", asked.command),
                    ClientCommand::Merchant(asked) => format!("{:?}", asked.command),
                    ClientCommand::Purchase(asked) => format!("{:?}", asked.command),
                    ClientCommand::Skill(asked) => format!("{:?}", asked.command),
                    other => panic!("{other:?}"),
                })
                .collect();
            let world = app.world();
            (
                asked,
                world.resource::<Shown>().is_open(WindowId::Bank),
                world
                    .resource::<OnlineState>()
                    .world()
                    .requests()
                    .iter()
                    .count(),
            )
        });
        assert_eq!(asked[0], asked[1], "{kind:?} {class}");
        assert_eq!(asked[0], asked[2], "{kind:?} {class}");
        assert_eq!(
            asked[0].0.len(),
            usize::from(class != BANKER_CLASS),
            "{asked:?}"
        );
        assert_eq!(asked[0].1, class == BANKER_CLASS);
    }
}
