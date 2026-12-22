use super::*;
use crate::controls_base::Interaction;
use crate::online::OnlineState;
use eq_client_core::{WorldEvent, ZoneOffer};
use eq_client_core::{chat::ChatCommand, stamp::Stamp, stamp::Stamped};

#[test]
fn cursor_preflight_blocks_unknown_held_and_promoted_items_without_touching_them() {
    use eq_client_core::inventory::{InventorySlot, InventoryUpdate};
    let mut app = admitted();
    app.world_mut()
        .resource_mut::<Bridge>()
        .require_empty_cursor = true;
    let source = "press(\"W\")\n";
    assert_eq!(start(&mut app, 1, source).code, "cursor_inventory_unknown");
    let mut item = crate::preview::items().remove(0);
    item.slot = InventorySlot::CURSOR;
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        session::inventory(&mut online, InventoryUpdate::Snapshot(vec![item.clone()]));
        session::empty_carried_coins(&mut online);
    }
    assert_eq!(start(&mut app, 2, source).code, "cursor_item");
    item.details.id += 1;
    session::inventory(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        InventoryUpdate::Cursor(vec![item.clone()]),
    );
    assert_eq!(start(&mut app, 3, source).code, "cursor_queued");
    let value: Value =
        serde_json::from_slice(&app.world().resource::<Bridge>().snapshot()).unwrap();
    assert_eq!(value["cursor_setup"]["queued"], 1);
    assert_eq!(value["cursor_setup"]["required_by_default"], true);
    assert!(!app.world().contains_resource::<Script>());
    assert!(
        !app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyW)
    );
    // Only received removals, never the start check, may clear the queue.
    session::inventory(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        InventoryUpdate::Remove(InventorySlot::CURSOR),
    );
    assert_eq!(start(&mut app, 4, source).code, "cursor_item");
    let world = app.world().resource::<OnlineState>().world();
    assert_eq!(
        world.inventory().items().get(&InventorySlot::CURSOR),
        Some(&item)
    );
    session::inventory(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        InventoryUpdate::Remove(InventorySlot::CURSOR),
    );
    assert_eq!(start(&mut app, 5, "wait(100)\n").code, "start_queued");
}

#[test]
fn cursor_preflight_requires_known_empty_money_and_allows_an_explicit_fixture() {
    use eq_client_core::{Coins, inventory::InventoryUpdate};
    let mut app = admitted();
    app.world_mut()
        .resource_mut::<Bridge>()
        .require_empty_cursor = true;
    session::inventory(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        InventoryUpdate::Snapshot(vec![]),
    );
    assert_eq!(
        start(&mut app, 1, "wait(100)\n").code,
        "cursor_coins_unknown"
    );
    session::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::CoinsElsewhere {
            cursor: Coins {
                copper: 1,
                ..default()
            },
            bank: Coins::default(),
            given: Coins::default(),
            offered: Coins::default(),
        }],
    );
    assert_eq!(start(&mut app, 2, "wait(100)\n").code, "cursor_coins");
    assert_eq!(
        request(
            &mut app,
            3,
            json!({
                "op":"start", "source":"wait(100)\n", "require_empty_cursor":false
            })
        )
        .code,
        "start_queued"
    );
}

#[test]
fn cursor_preflight_rechecks_received_inventory_before_first_input_dispatch() {
    use eq_client_core::inventory::{InventorySlot, InventoryUpdate};
    let mut app = admitted();
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        session::empty_carried_coins(&mut online);
        session::inventory(&mut online, InventoryUpdate::Snapshot(vec![]));
    }
    app.add_systems(
        Update,
        (|mut online: ResMut<OnlineState>| {
            let mut item = crate::preview::items().remove(0);
            item.slot = InventorySlot::CURSOR;
            session::inventory(&mut online, InventoryUpdate::Cursor(vec![item]));
        })
        .before(super::super::super::guard_scope),
    );
    assert_eq!(
        request(
            &mut app,
            1,
            json!({
                "op":"start", "source":"press(\"W\")\n", "require_empty_cursor":true
            })
        )
        .code,
        "start_queued"
    );
    assert!(!app.world().contains_resource::<Script>());
    let status = app.world().resource::<RunStatus>();
    assert_eq!(status.phase(), Phase::Failed);
    assert!(
        status
            .events()
            .back()
            .unwrap()
            .message
            .contains("cursor_item")
    );
    assert!(
        !app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyW)
    );
}

mod cursor_storage {
    use super::*;
    use crate::inventory::InventoryState;
    use eq_client_core::{
        ClientCommand,
        inventory::{
            InventoryAnswer, InventoryCommand, InventoryMove, InventorySlot, InventoryUpdate,
            MoveRules,
        },
        stamp::Admitted,
    };
    use std::sync::mpsc::Receiver;

    fn setup(queued: bool, full: bool) -> (App, Receiver<ClientCommand>) {
        let mut app = admitted();
        let (tx, rx) = std::sync::mpsc::sync_channel(4);
        app.insert_resource(crate::outbox::Outbox::new(Some(tx)));
        {
            let mut bridge = app.world_mut().resource_mut::<Bridge>();
            bridge.require_empty_cursor = true;
            bridge.store_cursor_items = true;
        }
        {
            let mut online = app.world_mut().resource_mut::<OnlineState>();
            session::empty_carried_coins(&mut online);
            let mut item = crate::preview::items().remove(0);
            item.slot = InventorySlot::CURSOR;
            let mut items = vec![item.clone()];
            if full {
                for slot in 22..=29 {
                    let mut occupied = item.clone();
                    occupied.slot = InventorySlot(slot);
                    occupied.details.id += u32::try_from(slot).unwrap();
                    items.push(occupied);
                }
            }
            session::inventory(&mut online, InventoryUpdate::Snapshot(items));
            if queued {
                item.details.id += 1;
                session::inventory(&mut online, InventoryUpdate::Cursor(vec![item]));
            }
        }
        (app, rx)
    }

    fn begin(app: &mut App) {
        assert_eq!(
            start(app, 1, "press(\"W\")\nwait(1000)\n").code,
            "start_queued"
        );
        frame(app, 10);
        assert!(
            !app.world()
                .resource::<ButtonInput<KeyCode>>()
                .pressed(KeyCode::KeyW)
        );
    }

    fn movement(rx: &Receiver<ClientCommand>, destination: i32) -> InventoryMove {
        let ClientCommand::Inventory(Stamped {
            stamp,
            command: InventoryCommand::Move(command),
        }) = rx.try_recv().unwrap()
        else {
            panic!("expected inventory move")
        };
        assert_eq!(stamp.session_id, 7);
        assert_eq!(command.from, InventorySlot::CURSOR);
        assert_eq!(command.to, InventorySlot(destination));
        assert!(command.sequence.is_some());
        assert!(rx.try_recv().is_err());
        command
    }

    // The real outbox and projection were used. Deliver the corresponding
    // worker result and controller notification without a network connection.
    fn answer(app: &mut App, command: &InventoryMove, sent: bool) {
        let error = (!sent).then(|| "Move refused".to_owned());
        let data = {
            let mut online = app.world_mut().resource_mut::<OnlineState>();
            let update = sent.then(|| {
                // Plan from the worker's pre-move snapshot. Queue promotion
                // happens when the prediction is applied, not in the reply.
                let player = online.world().player().unwrap();
                let actor = eq_client_core::inventory::InventoryActor {
                    bank_access: false,
                    class: player.class,
                    deity: player.deity,
                    dual_wield: None,
                    race: player.race,
                    level: player.level,
                    trade_slots: 0,
                    trade_no_drop: true,
                    world_container: false,
                };
                online
                    .world()
                    .worker_inventory()
                    .plan_move_for(MoveRules::EqEmu, command, actor)
                    .unwrap()
            });
            session::news(
                &mut online,
                [WorldEvent::InventoryAnswer(Admitted {
                    session_id: 7,
                    event: InventoryAnswer::Action {
                        revision: command.revision,
                        sequence: command.sequence,
                        update,
                        error: error.clone(),
                    },
                })],
            );
            online.world().inventory().clone()
        };
        app.world_mut()
            .resource_mut::<InventoryState>()
            .action_result(7, command.revision, error, true, &data);
    }

    fn settle(app: &mut App) {
        session::inventory(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            InventoryUpdate::Settled,
        );
    }

    fn failed(app: &App, rx: &Receiver<ClientCommand>, reason: &str) {
        assert!(rx.try_recv().is_err());
        assert!(!app.world().contains_resource::<Script>());
        let status = app.world().resource::<RunStatus>();
        assert_eq!(status.phase(), Phase::Failed);
        let message = &status.events().back().unwrap().message;
        assert!(message.contains(reason), "{message}");
        assert!(
            !app.world()
                .resource::<ButtonInput<KeyCode>>()
                .pressed(KeyCode::KeyW)
        );
    }

    #[test]
    fn stores_each_queued_item_once_and_requires_settlement_before_script_input() {
        let (mut app, rx) = setup(true, false);
        begin(&mut app);
        let first = movement(&rx, 22);
        frame(&mut app, 20);
        assert!(rx.try_recv().is_err());
        answer(&mut app, &first, true);
        frame(&mut app, 30);
        assert!(rx.try_recv().is_err());
        settle(&mut app);
        frame(&mut app, 40);
        let second = movement(&rx, 23);
        answer(&mut app, &second, true);
        frame(&mut app, 50);
        assert!(
            !app.world()
                .resource::<ButtonInput<KeyCode>>()
                .pressed(KeyCode::KeyW)
        );
        settle(&mut app);
        frame(&mut app, 60);
        let status = app.world().resource::<Script>().status();
        assert_eq!(
            status
                .events()
                .iter()
                .filter(|e| e.message == "Cursor storage settled")
                .count(),
            1
        );
        let inventory = app
            .world()
            .resource::<OnlineState>()
            .world()
            .worker_inventory();
        assert_eq!(inventory.queued().count(), 0);
        assert!(!inventory.items().contains_key(&InventorySlot::CURSOR));
        assert_eq!(inventory.items()[&InventorySlot(22)].details.id, 1);
        assert_eq!(inventory.items()[&InventorySlot(23)].details.id, 2);
        assert!(
            app.world()
                .resource::<ButtonInput<KeyCode>>()
                .pressed(KeyCode::KeyW)
        );
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn storage_requires_an_executable_start_before_moving_anything() {
        let (mut app, rx) = setup(true, false);
        for (id, source) in [(1, "# empty\n"), (2, "def later():\n    press(\"W\")\n")] {
            let receipt = start(&mut app, id, source);
            assert_eq!(receipt.code, "invalid_program", "{source}");
            assert_eq!(receipt.run_id, None);
            frame(&mut app, id * 10);
            assert!(!app.world().contains_resource::<Script>());
            assert!(rx.try_recv().is_err());
        }
        let online = app.world().resource::<OnlineState>();
        let inventory = online.world().worker_inventory();
        assert_eq!(inventory.queued().count(), 1);
        assert!(inventory.items().contains_key(&InventorySlot::CURSOR));
    }

    #[test]
    fn full_inventory_keeps_item_and_stops_before_script_input() {
        let (mut app, rx) = setup(false, true);
        begin(&mut app);
        failed(&app, &rx, "cursor_no_room");
        assert!(
            app.world()
                .resource::<OnlineState>()
                .world()
                .worker_inventory()
                .items()
                .contains_key(&InventorySlot::CURSOR)
        );
    }

    #[test]
    fn refusal_timeout_and_replacement_never_repeat_the_move() {
        for case in ["refusal", "timeout", "replacement"] {
            let (mut app, rx) = setup(false, false);
            begin(&mut app);
            let command = movement(&rx, 22);
            let expected = match case {
                "refusal" => {
                    answer(&mut app, &command, false);
                    "cursor_move_changed"
                }
                "timeout" => "cursor_timeout",
                _ => {
                    enter(
                        &mut app.world_mut().resource_mut::<OnlineState>(),
                        8,
                        "samplezone",
                    );
                    "cursor_admission_changed"
                }
            };
            frame(&mut app, if case == "timeout" { 61_000 } else { 20 });
            failed(&app, &rx, expected);
        }
    }

    #[test]
    fn partial_stack_uses_free_capacity_and_leaves_the_remainder_if_full() {
        let (mut app, rx) = setup(false, true);
        {
            let mut online = app.world_mut().resource_mut::<OnlineState>();
            let mut carried = crate::preview::items().remove(4);
            carried.slot = InventorySlot(26);
            carried.stack_count = Some(18);
            let mut cursor = carried.clone();
            cursor.slot = InventorySlot::CURSOR;
            cursor.stack_count = Some(5);
            session::inventory(&mut online, InventoryUpdate::Set(vec![carried]));
            session::inventory(&mut online, InventoryUpdate::Set(vec![cursor]));
        }
        begin(&mut app);
        let first = movement(&rx, 26);
        answer(&mut app, &first, true);
        settle(&mut app);
        frame(&mut app, 20);
        failed(&app, &rx, "cursor_no_room");
        let inventory = app
            .world()
            .resource::<OnlineState>()
            .world()
            .worker_inventory();
        assert_eq!(inventory.items()[&InventorySlot(26)].stack_count, Some(20));
        assert_eq!(
            inventory.items()[&InventorySlot::CURSOR].stack_count,
            Some(3)
        );
    }

    #[test]
    fn stop_during_storage_never_advances_to_the_next_item() {
        let (mut app, rx) = setup(true, false);
        begin(&mut app);
        let first = movement(&rx, 22);
        let stop = request(&mut app, 2, json!({"op":"stop","run_id":1}));
        assert_eq!(stop.code, "stop_requested");
        answer(&mut app, &first, true);
        settle(&mut app);
        frame(&mut app, 30);
        assert_eq!(app.world().resource::<RunStatus>().phase(), Phase::Stopped);
        assert!(rx.try_recv().is_err());
        assert!(
            app.world()
                .resource::<OnlineState>()
                .world()
                .worker_inventory()
                .items()
                .contains_key(&InventorySlot::CURSOR)
        );
    }

    #[test]
    fn a_scoped_start_cannot_store_in_the_wrong_zone() {
        let (mut app, rx) = setup(true, false);
        let receipt = request(
            &mut app,
            1,
            json!({"op":"start","source":"wait(1000)\n","expected_world":{"admission_id":7,"zone":"other"}}),
        );
        assert_eq!(receipt.code, "start_queued");
        frame(&mut app, 10);
        refused(&app);
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn empty_cursor_dispatches_the_first_step_after_the_receive_pass_in_both_modes() {
        for store in [false, true] {
            let (mut app, rx) = setup(false, false);
            app.world_mut().resource_mut::<Bridge>().store_cursor_items = store;
            session::inventory(
                &mut app.world_mut().resource_mut::<OnlineState>(),
                InventoryUpdate::Remove(InventorySlot::CURSOR),
            );
            let receipt = request(
                &mut app,
                1,
                json!({"op":"start","source":"press(\"W\")\nwait(1000)\n","require_empty_cursor":true}),
            );
            assert_eq!(receipt.code, "start_queued");
            assert!(
                !app.world()
                    .resource::<ButtonInput<KeyCode>>()
                    .pressed(KeyCode::KeyW)
            );
            frame(&mut app, 10);
            assert!(
                app.world()
                    .resource::<ButtonInput<KeyCode>>()
                    .pressed(KeyCode::KeyW)
            );
            assert!(rx.try_recv().is_err());
        }
    }

    #[test]
    fn currency_or_a_changed_cursor_never_authorizes_automatic_storage() {
        for change_item in [false, true] {
            let (mut app, rx) = setup(false, false);
            assert_eq!(
                start(&mut app, 1, "press(\"W\")\nwait(1000)\n").code,
                "start_queued"
            );
            let reason = if change_item {
                session::inventory(
                    &mut app.world_mut().resource_mut::<OnlineState>(),
                    InventoryUpdate::Remove(InventorySlot::CURSOR),
                );
                "cursor_inventory_changed"
            } else {
                session::news(
                    &mut app.world_mut().resource_mut::<OnlineState>(),
                    [WorldEvent::CoinsElsewhere {
                        cursor: eq_client_core::Coins {
                            gold: 1,
                            ..default()
                        },
                        bank: default(),
                        given: default(),
                        offered: default(),
                    }],
                );
                "cursor_coins"
            };
            frame(&mut app, 10);
            failed(&app, &rx, reason);
        }
    }

    #[test]
    fn intentional_preloaded_start_never_moves_an_item() {
        let (mut app, rx) = setup(true, false);
        assert_eq!(
            request(
                &mut app,
                1,
                json!({"op":"start","source":"wait(1000)\n","require_empty_cursor":false})
            )
            .code,
            "start_queued"
        );
        frame(&mut app, 10);
        assert!(rx.try_recv().is_err());
        assert!(app.world().contains_resource::<Script>());
    }
}

fn admitted() -> App {
    let mut app = app();
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .local_session = true;
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        online.enabled = true;
        enter(&mut online, 7, "samplezone");
    }
    app.add_systems(
        Update,
        (
            crate::chat::guard_script_requests,
            super::super::super::guard_scope,
            observe,
        )
            .chain(),
    );
    app
}

fn enter(online: &mut OnlineState, id: u64, zone: &str) {
    session::admit(online, id, session::player(9));
    session::news(
        online,
        [WorldEvent::Entered {
            capabilities: eq_client_core::Capability::ALL.to_vec(),
            choices: Vec::new(),
            session_id: id,
            zone: zone.into(),
            player: Box::new(session::player(9)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }],
    );
}

fn scoped(app: &mut App, source: &str) -> Receipt {
    request(
        app,
        1,
        json!({"op":"start","source":source,
        "expected_world":{"admission_id":7,"zone":"samplezone"}}),
    )
}

fn refused(app: &App) {
    assert!(!app.world().contains_resource::<Script>());
    let status = app.world().resource::<RunStatus>();
    assert_eq!(status.phase(), Phase::Failed);
    assert!(status.scope_refused);
    assert!(
        status
            .events()
            .back()
            .unwrap()
            .message
            .contains("World scope refused")
    );
    let keys = app.world().resource::<ButtonInput<KeyCode>>();
    assert!(!keys.pressed(KeyCode::KeyW));
    assert!(!keys.pressed(KeyCode::KeyA));
    assert!(!keys.just_pressed(KeyCode::KeyA));
}

#[test]
fn a_queued_action_requires_both_exact_current_identifiers() {
    for (id, zone) in [(8, "samplezone"), (7, "otherzone"), (7, "SampleZone")] {
        let mut app = admitted();
        enter(&mut app.world_mut().resource_mut::<OnlineState>(), id, zone);
        assert_eq!(scoped(&mut app, "press(\"A\")\n").code, "start_queued");
        refused(&app);
        let value: Value =
            serde_json::from_slice(&app.world().resource::<Bridge>().snapshot()).unwrap();
        assert_eq!(
            value["run"]["expected_world"],
            json!({"admission_id":7,"zone":"samplezone"})
        );
        assert_eq!(value["run"]["scope_refused"], true);
        assert_eq!(value["world"], json!({"admission_id":id,"zone":zone}));
        // Reading status and an explicitly unscoped recovery remain possible.
        assert_eq!(request(&mut app, 2, json!({"op":"status"})).code, "status");
        assert_eq!(start(&mut app, 3, "wait(1000)\n").code, "start_queued");
        assert_eq!(
            request(&mut app, 4, json!({"op":"stop","run_id":2})).code,
            "stop_requested"
        );
    }
}

#[test]
fn waits_loops_and_paused_runs_cannot_resume_in_a_new_admission_of_the_same_zone() {
    for source in [
        "wait(1000)\npress(\"A\")\n",
        "for _ in range(2):\n    wait(1000)\n    press(\"A\")\n",
    ] {
        for paused in [false, true] {
            let mut app = admitted();
            scoped(&mut app, source);
            if paused {
                app.world_mut()
                    .resource_mut::<RunControl>()
                    .request(Request::Pause);
                frame(&mut app, 1000);
                frame(&mut app, 1001);
                assert_eq!(
                    app.world().resource::<Script>().status().phase(),
                    Phase::Paused
                );
            }
            enter(
                &mut app.world_mut().resource_mut::<OnlineState>(),
                8,
                "samplezone",
            );
            frame(&mut app, 2000);
            refused(&app);
        }
    }
}

#[test]
fn a_transfer_withdraws_scoped_held_input_and_pending_clicks() {
    let mut app = admitted();
    scoped(&mut app, "hold(\"W\", 1000)\npress(\"A\")\n");
    assert!(
        app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyW)
    );
    let button = app
        .world_mut()
        .spawn((
            Node::default(),
            Interaction::Pressed,
            InheritedVisibility::VISIBLE,
        ))
        .id();
    {
        let mut script = app.world_mut().resource_mut::<Script>();
        script.clicked = Some(MouseButton::Left);
        script.pressed = Some(button);
    }
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    session::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::ZoneTransfer(ZoneOffer {
            zone_id: 2,
            instance_id: 0,
            position: default(),
            reason: 0,
            to_bind: false,
            solicited: true,
        })],
    );
    frame(&mut app, 10);
    refused(&app);
    assert_eq!(
        app.world().get::<Interaction>(button),
        Some(&Interaction::None)
    );
    assert!(
        !app.world()
            .resource::<crate::clicks::LeftButton>()
            .clicked(button)
    );
}

fn receive_new_admission(app: &mut App) {
    app.add_systems(
        Update,
        (|mut online: ResMut<OnlineState>| enter(&mut online, 8, "samplezone"))
            .before(super::super::super::guard_scope),
    );
}

#[test]
fn late_waiting_scope_refusal_preserves_native_click_and_release() {
    let mut app = admitted();
    scoped(&mut app, "wait(1000)\n");
    let native = app
        .world_mut()
        .spawn((
            Node::default(),
            Interaction::Pressed,
            InheritedVisibility::VISIBLE,
        ))
        .id();
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    frame(&mut app, 1);
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .clear();
    *app.world_mut().get_mut::<Interaction>(native).unwrap() = Interaction::Hovered;
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .release(MouseButton::Left);
    // clicks::track sees the native release in PreUpdate, then Receive
    // withdraws the script world before the ordinary Input handlers run.
    receive_new_admission(&mut app);
    frame(&mut app, 2);
    refused(&app);
    assert!(
        app.world()
            .resource::<crate::clicks::LeftButton>()
            .clicked(native)
    );
    assert!(
        app.world()
            .resource::<ButtonInput<MouseButton>>()
            .just_released(MouseButton::Left)
    );
    assert_eq!(
        app.world().get::<Interaction>(native),
        Some(&Interaction::Hovered)
    );
}

#[test]
fn late_waiting_scope_refusal_preserves_an_unrelated_native_hotbar_drag() {
    use crate::hud::hotbar::{
        Action,
        carry::{self, Carry, Pickable, Presses, Source},
    };
    use bevy::{ecs::system::RunSystemOnce, ui::RelativeCursorPosition};
    let mut app = admitted();
    scoped(&mut app, "wait(1000)\n");
    app.world_mut().spawn((
        Node::default(),
        Interaction::Pressed,
        InheritedVisibility::VISIBLE,
        Pickable(Source::Fixed(Action::Sit)),
        RelativeCursorPosition {
            cursor_over: true,
            normalized: Some(Vec2::ZERO),
        },
    ));
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    app.world_mut().run_system_once(carry::route).unwrap();
    assert!(app.world().resource::<Presses>().pending());
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .clear();
    app.world_mut().resource_mut::<Presses>().hold_past();
    app.world_mut().run_system_once(carry::route).unwrap();
    assert_eq!(app.world().resource::<Carry>().hotkey(), Some(Action::Sit));
    let own_right = app
        .world_mut()
        .spawn((
            Node::default(),
            Interaction::Pressed,
            InheritedVisibility::VISIBLE,
        ))
        .id();
    {
        let mut script = app.world_mut().resource_mut::<Script>();
        script.clicked = Some(MouseButton::Right);
        script.pressed = Some(own_right);
    }
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Right);
    receive_new_admission(&mut app);
    frame(&mut app, 2);
    refused(&app);
    // Check the script barrier's output before a hotbar handler applies its
    // own admission/profile rules. The script cannot erase native ownership.
    assert!(app.world().resource::<Presses>().pending());
    assert_eq!(app.world().resource::<Carry>().hotkey(), Some(Action::Sit));
    assert_eq!(
        app.world().get::<Interaction>(own_right),
        Some(&Interaction::None)
    );
    assert!(
        app.world()
            .resource::<ButtonInput<MouseButton>>()
            .pressed(MouseButton::Left)
    );
}

#[test]
fn late_scope_refusal_cancels_only_the_owned_pending_or_just_released_click() {
    use crate::{
        hud::hotbar::{
            Action,
            carry::{self, Pickable, Presses, Source},
        },
        script::{ClickTarget, Step},
    };
    use bevy::{ecs::system::RunSystemOnce, ui::RelativeCursorPosition};
    for released_in_preupdate in [false, true] {
        let mut app = admitted();
        super::super::super::install_input(&mut app);
        scoped(&mut app, "wait(1000)\n");
        let own = app
            .world_mut()
            .spawn((
                Node::default(),
                Interaction::Pressed,
                InheritedVisibility::VISIBLE,
                Pickable(Source::Fixed(Action::Sit)),
                RelativeCursorPosition {
                    cursor_over: true,
                    normalized: Some(Vec2::ZERO),
                },
            ))
            .id();
        {
            let mut script = app.world_mut().resource_mut::<Script>();
            script.clicked = Some(MouseButton::Left);
            script.pressed = Some(own);
        }
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        frame(&mut app, 1);
        app.world_mut().run_system_once(carry::route).unwrap();
        assert!(app.world().resource::<Presses>().pending());
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .clear();
        if released_in_preupdate {
            // Exercise the real driver's hold-release branch. It clears
            // Script::pressed before Receive, retaining the authored target.
            app.world_mut().resource_mut::<Script>().current = Some((
                Step::HoldClick(
                    ClickTarget::Button("synthetic", "own"),
                    Duration::from_millis(1),
                ),
                Duration::ZERO,
            ));
        }
        receive_new_admission(&mut app);
        frame(&mut app, 2);
        refused(&app);
        assert!(
            !app.world()
                .resource::<crate::clicks::LeftButton>()
                .clicked(own)
        );
        assert!(!app.world().resource::<Presses>().pending());
        assert!(!app.world().resource::<Presses>().clicked(own));
        assert_eq!(
            app.world().get::<Interaction>(own),
            Some(&Interaction::None)
        );
    }
}

#[test]
fn receiving_a_new_world_after_preupdate_cancels_that_frames_synthetic_edges() {
    #[derive(Resource, Default)]
    struct Change(bool);
    fn change(mut change: ResMut<Change>, mut online: ResMut<OnlineState>) {
        if std::mem::take(&mut change.0) {
            enter(&mut online, 8, "samplezone");
        }
    }
    let mut app = admitted();
    super::super::super::install_input(&mut app);
    app.init_resource::<Change>()
        .add_systems(Update, change.before(super::super::super::guard_scope));
    scoped(&mut app, "wait(1)\npress(\"A\")\n");
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyK);
    let native = app
        .world_mut()
        .write_message(bevy::input::keyboard::KeyboardInput {
            key_code: KeyCode::KeyK,
            logical_key: bevy::input::keyboard::Key::Character("k".into()),
            state: bevy::input::ButtonState::Pressed,
            text: Some("k".into()),
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
    app.world_mut().resource_mut::<Change>().0 = true;
    frame(&mut app, 1);
    refused(&app);
    assert!(
        app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyK)
    );
    let messages = app
        .world()
        .resource::<Messages<bevy::input::keyboard::KeyboardInput>>();
    let mut cursor = messages.get_cursor();
    assert!(
        cursor
            .read(messages)
            .filter(|event| event.key_code == KeyCode::KeyA)
            .all(|event| !event.state.is_pressed() && event.text.is_none())
    );
    let (native, _) = messages.get_message(native.unwrap().id).unwrap();
    assert!(native.state.is_pressed());
    assert_eq!(native.text.as_deref(), Some("k"));
}

#[test]
fn delayed_social_dispatch_checks_the_current_world_even_before_driver_observation() {
    let mut app = admitted();
    scoped(&mut app, "wait(1000)\n");
    let owner = app.world().resource::<Script>().status().identity.clone();
    assert!(
        app.world()
            .resource::<Script>()
            .social_dispatch(&owner, app.world().resource::<OnlineState>())
            .is_some()
    );
    enter(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        8,
        "samplezone",
    );
    assert!(
        app.world()
            .resource::<Script>()
            .social_dispatch(&owner, app.world().resource::<OnlineState>())
            .is_none()
    );
}

#[test]
fn controlled_gm_and_chat_queue_the_originating_admission() {
    use eq_client_core::{ClientCommand, OutboundChat};
    let mut app = admitted();
    let (queue, received) = std::sync::mpsc::sync_channel(4);
    app.insert_resource(crate::outbox::Outbox::new(Some(queue)));
    scoped(
        &mut app,
        "gm(\"level 1\")\nchat(\"say synthetic\")\nwait(1000)\n",
    );
    for ms in 1..10 {
        frame(&mut app, ms);
    }
    for expected in ["#level 1", "synthetic"] {
        let ClientCommand::Chat(Stamped { stamp, command }) = received.try_recv().unwrap() else {
            panic!("expected the words {expected:?}");
        };
        assert_eq!(
            (stamp.session_id, command),
            (
                7,
                ChatCommand::InAdmission {
                    message: OutboundChat::Say(expected.into()),
                    tongue: eq_client_core::Tongue::COMMON
                }
            )
        );
    }
    request(&mut app, 2, json!({"op":"stop","run_id":1}));
    app.world()
        .resource::<crate::outbox::Outbox>()
        .send(
            app.world().resource::<OnlineState>().world(),
            ClientCommand::SendChat(OutboundChat::Say("native".into())),
        )
        .unwrap();
    assert!(matches!(
        received.try_recv(),
        Ok(ClientCommand::SendChat(_))
    ));
}

#[test]
fn synthetic_enter_stamps_its_draft_without_changing_native_chat() {
    use eq_client_core::ClientCommand;
    let mut app = admitted();
    super::super::super::install_input(&mut app);
    let (queue, received) = std::sync::mpsc::sync_channel(4);
    app.insert_resource(crate::outbox::Outbox::new(Some(queue)))
        .add_systems(
            Update,
            crate::chat::input.after(super::super::super::guard_scope),
        );
    scoped(
        &mut app,
        "press(\"Enter\")\npress(\"H\")\npress(\"I\")\npress(\"Enter\")\nwait(1000)\n",
    );
    for ms in 1..20 {
        frame(&mut app, ms);
    }
    assert!(matches!(
        received.try_recv(),
        Ok(ClientCommand::Chat(Stamped {
            stamp: Stamp { session_id: 7, .. },
            command: ChatCommand::InAdmission { .. }
        }))
    ));
    assert!(received.try_recv().is_err());
}

#[test]
fn a_scripted_hail_key_queues_a_current_admission_message() {
    use eq_client_core::ClientCommand;
    let mut app = admitted();
    let (queue, received) = std::sync::mpsc::sync_channel(4);
    app.insert_resource(crate::outbox::Outbox::new(Some(queue)))
        .insert_resource(crate::keys::testing::map(&[(
            crate::keys::Act::Hail,
            crate::keys::Chord::key(KeyCode::KeyY),
        )]))
        .add_systems(
            Update,
            crate::combat::input.after(super::super::super::guard_scope),
        );
    scoped(&mut app, "press(\"Y\")\nwait(1000)\n");
    assert!(matches!(
        received.try_recv(),
        Ok(ClientCommand::Chat(Stamped {
            stamp: Stamp { session_id: 7, .. },
            command: ChatCommand::InAdmission { .. }
        }))
    ));
}

#[test]
fn the_outbox_answers_for_the_script_only_while_its_input_is_the_scripts() {
    /// The admission each frame's sends are bound to.
    #[derive(Resource, Default)]
    struct Issued(Vec<Option<u64>>);
    fn note(
        online: Res<OnlineState>,
        outbox: ResMut<crate::outbox::Outbox>,
        mut issued: ResMut<Issued>,
    ) {
        issued.0.push(
            outbox
                .script_world(online.world())
                .map(|world| world.admission_id),
        );
    }
    #[derive(Resource, Default)]
    struct Change(bool);
    fn change(mut change: ResMut<Change>, mut online: ResMut<OnlineState>) {
        if std::mem::take(&mut change.0) {
            enter(&mut online, 8, "samplezone");
        }
    }
    let mut app = admitted();
    super::super::super::install_input(&mut app);
    let (queue, _received) = std::sync::mpsc::sync_channel(4);
    app.insert_resource(crate::outbox::Outbox::new(Some(queue)))
        .init_resource::<Issued>()
        .init_resource::<Change>()
        .add_systems(
            Update,
            (
                change.before(super::super::super::guard_scope),
                note.after(super::super::super::guard_scope),
            ),
        );
    let last = |app: &App| *app.world().resource::<Issued>().0.last().unwrap();
    frame(&mut app, 1);
    assert_eq!(last(&app), None, "no script runs");
    scoped(&mut app, "wait(1000)\n");
    frame(&mut app, 2);
    assert_eq!(last(&app), Some(7), "a key or click here is the script's");
    // The player holds a key: what is sent now is the player's.
    for (ms, state, expected) in [
        (3, bevy::input::ButtonState::Pressed, None),
        (4, bevy::input::ButtonState::Released, None),
        (5, bevy::input::ButtonState::Released, Some(7)),
    ] {
        if ms < 5 {
            app.world_mut()
                .write_message(bevy::input::keyboard::KeyboardInput {
                    key_code: KeyCode::KeyK,
                    logical_key: bevy::input::keyboard::Key::Character("k".into()),
                    state,
                    text: None,
                    repeat: false,
                    window: Entity::PLACEHOLDER,
                });
        }
        frame(&mut app, ms);
        assert_eq!(last(&app), expected, "{ms}");
    }
    // The client's own sends for a new admission are not the old run's.
    app.world_mut().resource_mut::<Change>().0 = true;
    frame(&mut app, 6);
    refused(&app);
    assert_eq!(last(&app), None);
}

#[test]
fn deferred_target_world_stamp_is_withdrawn_but_native_replacement_survives() {
    use crate::script::ExpectedWorld;
    for native_replacement in [false, true] {
        let mut app = admitted();
        {
            let mut chat = app.world_mut().resource_mut::<crate::chat::ChatState>();
            crate::chat::client_request_in_scope(
                "/target Scoped",
                &mut chat,
                Some(ExpectedWorld {
                    admission_id: 7,
                    zone: "samplezone".into(),
                }),
            )
            .unwrap()
            .unwrap();
            if native_replacement {
                crate::chat::client_request("/target Native", &mut chat)
                    .unwrap()
                    .unwrap();
            }
        }
        enter(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            8,
            "samplezone",
        );
        frame(&mut app, 1);
        assert_eq!(
            app.world()
                .resource::<crate::chat::ChatState>()
                .requested_target
                .as_deref(),
            native_replacement.then_some("Native")
        );
    }
}

#[test]
fn deferred_guild_world_stamp_is_withdrawn_but_native_replacement_survives() {
    use crate::{guild::Command, script::ExpectedWorld};
    for (admission, zone) in [(8, "samplezone"), (7, "otherzone")] {
        for native_replacement in [false, true] {
            let mut app = admitted();
            {
                let mut chat = app.world_mut().resource_mut::<crate::chat::ChatState>();
                crate::chat::client_request_in_scope(
                    "/guildmotd scoped",
                    &mut chat,
                    Some(ExpectedWorld {
                        admission_id: 7,
                        zone: "samplezone".into(),
                    }),
                )
                .unwrap()
                .unwrap();
                if native_replacement {
                    crate::chat::client_request("/guildmotd native", &mut chat)
                        .unwrap()
                        .unwrap();
                }
            }
            enter(
                &mut app.world_mut().resource_mut::<OnlineState>(),
                admission,
                zone,
            );
            frame(&mut app, 1);
            assert_eq!(
                app.world().resource::<crate::chat::ChatState>().guild_asked,
                native_replacement.then(|| Command::SetMotd("native".into()))
            );
        }
    }
}

#[test]
fn scripted_follow_defers_to_ordinary_follow_without_a_network_command() {
    let mut app = admitted();
    let (queue, received) = std::sync::mpsc::sync_channel(4);
    app.insert_resource(crate::outbox::Outbox::new(Some(queue)));
    assert_eq!(
        scoped(&mut app, "slash(\"follow\")\nwait(1000)\n").code,
        "start_queued"
    );
    assert_eq!(app.world().resource::<RunStatus>().phase(), Phase::Running);
    assert!(
        app.world()
            .resource::<crate::chat::ChatState>()
            .follow_asked
            .is_some()
    );
    assert_eq!(
        app.world()
            .resource::<Script>()
            .status()
            .expected_world
            .as_ref(),
        Some(&crate::script::ExpectedWorld {
            admission_id: 7,
            zone: "samplezone".into(),
        })
    );
    assert!(received.try_recv().is_err());
}

#[test]
fn scripted_follow_world_stamp_is_withdrawn_but_native_replacement_survives() {
    for (admission, zone) in [(8, "samplezone"), (7, "otherzone")] {
        for native_replacement in [false, true] {
            let mut app = admitted();
            scoped(&mut app, "slash(\"follow\")\nwait(1000)\n");
            assert!(
                app.world()
                    .resource::<crate::chat::ChatState>()
                    .follow_asked
                    .is_some()
            );
            if native_replacement {
                crate::chat::client_request(
                    "/follow",
                    &mut app.world_mut().resource_mut::<crate::chat::ChatState>(),
                )
                .unwrap()
                .unwrap();
            }
            enter(
                &mut app.world_mut().resource_mut::<OnlineState>(),
                admission,
                zone,
            );
            frame(&mut app, 1);
            refused(&app);
            assert_eq!(
                app.world()
                    .resource::<crate::chat::ChatState>()
                    .follow_asked
                    .is_some(),
                native_replacement
            );
        }
    }
}

#[test]
fn stopping_before_a_follow_step_does_not_queue_follow() {
    let mut app = admitted();
    let (queue, received) = std::sync::mpsc::sync_channel(4);
    app.insert_resource(crate::outbox::Outbox::new(Some(queue)));
    scoped(&mut app, "wait(1000)\nslash(\"follow\")\n");
    assert_eq!(
        request(&mut app, 2, json!({"op":"stop","run_id":1})).code,
        "stop_requested"
    );
    frame(&mut app, 2000);
    assert!(!app.world().contains_resource::<Script>());
    assert_eq!(app.world().resource::<RunStatus>().phase(), Phase::Stopped);
    assert!(
        app.world()
            .resource::<crate::chat::ChatState>()
            .follow_asked
            .is_none()
    );
    assert!(received.try_recv().is_err());
}

#[test]
fn a_script_runs_a_chat_channel_command_as_typing_does() {
    // A script may do whatever the player can (6.584): slash() takes the
    // chat server's commands as the chat line does, and the typed handler
    // refuses what it refuses from the keyboard, such as the chat server's
    // mail words.
    for (command, queued) in [
        ("join general", 1),
        ("1 hello", 1),
        ("leaveall", 1),
        ("chat mailto Someone hi", 0),
    ] {
        let mut app = admitted();
        let (queue, _received) = std::sync::mpsc::sync_channel(4);
        app.insert_resource(crate::outbox::Outbox::new(Some(queue)));
        assert_eq!(
            scoped(&mut app, &format!("slash(\"{command}\")\n")).code,
            "start_queued",
            "{command}"
        );
        for ms in 1..10 {
            frame(&mut app, ms);
        }
        assert_eq!(
            app.world()
                .resource::<crate::chat::ChatState>()
                .channel_asked
                .len(),
            queued,
            "{command}"
        );
    }
}
