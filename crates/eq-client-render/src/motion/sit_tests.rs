use super::*;

fn running() -> (App, mpsc::Receiver<ClientCommand>) {
    let (mut app, receiver) = app();
    report_posture(&mut app, eq_client_core::PostureState::Standing);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::NumLock);
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(request),
    }) = receiver.try_recv().expect("autorun sends a move")
    else {
        panic!("expected the autorun move");
    };
    accept(&mut app, &stamp.on(request));
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    (app, receiver)
}

fn slash(app: &mut App, command: &str) {
    submit(app, command).unwrap();
}

fn submit(app: &mut App, command: &str) -> Result<(), String> {
    app.world_mut()
        .resource_scope(|world, mut online: Mut<online::OnlineState>| {
            crate::chat::commands::testing::game(
                command,
                &mut online,
                world.resource::<crate::outbox::Outbox>(),
                &Settings::default(),
            )
        })
}

#[test]
fn typed_sit_stops_autorun_before_the_posture_answer() {
    let (mut app, receiver) = running();
    slash(&mut app, "/sit");
    assert!(matches!(
        receiver.try_recv().unwrap(),
        ClientCommand::Posture(Stamped {
            command: PostureCommand::Set {
                posture: Posture::Sitting,
                ..
            },
            ..
        })
    ));
    // The worker has not replied yet. The accepted local request must stop
    // the latch without predicting the character's observed posture.
    app.update();
    assert!(!app.world().resource::<Controls>().choices.autorun);
    let world = app.world().resource::<online::OnlineState>().world();
    assert_eq!(
        world.posture(7),
        Some(eq_client_core::PostureState::Standing)
    );
    let position = world.player().unwrap().position;
    assert_no_travel(&receiver, position);
    report_posture(&mut app, eq_client_core::PostureState::Sitting);
    app.update();
    report_posture(&mut app, eq_client_core::PostureState::Standing);
    app.update();
    assert!(!app.world().resource::<Controls>().choices.autorun);
    assert_no_travel(&receiver, position);
}

fn assert_no_travel(
    receiver: &mpsc::Receiver<ClientCommand>,
    position: eq_client_core::WorldPosition,
) {
    for command in receiver.try_iter() {
        if let ClientCommand::Step(Stamped {
            command: StepCommand::Move(request),
            ..
        }) = command
        {
            assert_eq!(
                request.position, position,
                "a stop must not advance autorun"
            );
        }
    }
}

#[test]
fn typed_chat_sit_uses_the_same_input_stop_as_a_slash_button() {
    let (mut app, receiver) = running();
    crate::chat::commands::testing::button_in(&mut app, "/sit");
    assert!(matches!(
        receiver.try_recv().unwrap(),
        ClientCommand::Posture(Stamped {
            command: PostureCommand::Set {
                posture: Posture::Sitting,
                ..
            },
            ..
        })
    ));
    app.update();
    assert!(!app.world().resource::<Controls>().choices.autorun);
    let world = app.world().resource::<online::OnlineState>().world();
    assert_no_travel(&receiver, world.player().unwrap().position);
}

#[test]
fn ordinary_sit_key_toggle_and_hotbutton_stop_autorun_before_the_answer() {
    for key in [KeyCode::KeyX, KeyCode::KeyV, KeyCode::Digit9] {
        let (mut app, receiver) = running();
        crate::keys::testing::bind(
            &mut app,
            Act::SitStand,
            crate::keys::Chord::key(KeyCode::KeyX),
        );
        crate::keys::testing::bind(&mut app, Act::Sit, crate::keys::Chord::key(KeyCode::KeyV));
        app.init_resource::<ButtonInput<MouseButton>>()
            .insert_resource(crate::slash_commands::all())
            .init_resource::<crate::hud::GemPress>()
            .init_resource::<crate::hud::hotbar::Bindings>()
            .init_resource::<crate::spellbook::SpellNames>()
            .init_resource::<crate::spellbook::BookHand>()
            .add_systems(Update, crate::hud::actions.before(input));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        if key == KeyCode::KeyX {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::NumLock);
        }
        app.update();
        assert!(
            matches!(
                receiver.try_recv().unwrap(),
                ClientCommand::Posture(Stamped {
                    command: PostureCommand::Set {
                        posture: Posture::Sitting,
                        ..
                    },
                    ..
                })
            ),
            "{key:?}"
        );
        assert!(
            !app.world().resource::<Controls>().choices.autorun,
            "{key:?}"
        );
        let world = app.world().resource::<online::OnlineState>().world();
        assert_eq!(
            world.posture(7),
            Some(eq_client_core::PostureState::Standing)
        );
        assert_no_travel(&receiver, world.player().unwrap().position);
    }
}

#[test]
fn sitting_does_not_release_a_physically_held_forward_key() {
    let (mut app, receiver) = running();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::ArrowUp);
    slash(&mut app, "/sit");
    let _ = receiver.try_recv().unwrap();
    let before = app
        .world()
        .resource::<online::OnlineState>()
        .world()
        .player()
        .unwrap()
        .position;
    app.update();
    assert!(!app.world().resource::<Controls>().choices.autorun);
    assert!(
        app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::ArrowUp)
    );
    assert!(
        receiver.try_recv().is_err(),
        "the ordinary sample interval still applies"
    );
    let next = Instant::now() + Duration::from_millis(100);
    app.world_mut().resource_mut::<Controls>().test.now = Some(next);
    app.world_mut()
        .resource_mut::<crate::outbox::Outbox>()
        .set_test_time(next);
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(request),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("the actual forward key remains held");
    };
    assert_ne!(request.position, before);
    accept(&mut app, &stamp.on(request));
    // A later authoritative sit is still eligible for ordinary auto-stand
    // movement while forward remains held. Releasing the key ends that intent.
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear();
    report_posture(&mut app, eq_client_core::PostureState::Sitting);
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(request),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("held forward can still request movement from sitting");
    };
    accept(&mut app, &stamp.on(request));
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    let stopped = app
        .world()
        .resource::<online::OnlineState>()
        .world()
        .player()
        .unwrap()
        .position;
    app.update();
    assert_no_travel(&receiver, stopped);
}

#[test]
fn a_released_forward_key_does_not_rearm_autorun_after_sitting() {
    let (mut app, receiver) = running();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::ArrowUp);
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(request),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("forward moves before it is released");
    };
    accept(&mut app, &stamp.on(request));
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    slash(&mut app, "/sit");
    let _ = receiver.try_recv().unwrap();
    app.update();
    assert!(!app.world().resource::<Controls>().choices.autorun);
    let world = app.world().resource::<online::OnlineState>().world();
    assert_no_travel(&receiver, world.player().unwrap().position);
}

#[test]
fn a_busy_queue_does_not_cancel_autorun_for_an_unsent_sit() {
    let (mut app, receiver) = running();
    slash(&mut app, "/stand");
    slash(&mut app, "/stand");
    assert!(submit(&mut app, "/sit").is_err());
    assert_eq!(receiver.try_iter().count(), 2);
    app.update();
    assert!(app.world().resource::<Controls>().choices.autorun);
}

#[test]
fn a_script_facade_shares_the_seat_request_but_a_new_connection_drops_it() {
    for reconnect in [false, true] {
        let (mut app, receiver) = running();
        app.world_mut()
            .resource_scope(|world, mut online: Mut<online::OnlineState>| {
                let facade = world
                    .resource::<crate::outbox::Outbox>()
                    .for_script(Some(11));
                crate::chat::commands::testing::game(
                    "/sit",
                    &mut online,
                    &facade,
                    &Settings::default(),
                )
                .unwrap();
            });
        let _ = receiver.try_recv().unwrap();
        let (sender, _replacement_receiver) = mpsc::sync_channel(2);
        if reconnect {
            app.world_mut()
                .resource_mut::<crate::outbox::Outbox>()
                .connect(Some(sender));
        }
        app.update();
        assert_eq!(
            app.world().resource::<Controls>().choices.autorun,
            reconnect
        );
    }
}

#[test]
fn other_dialects_keep_waiting_for_their_existing_posture_update() {
    for generation in [
        eq_client_core::GameDialect::EqMac,
        eq_client_core::GameDialect::Rof2,
    ] {
        let (mut app, receiver) = running();
        online::testing::generation(
            &mut app.world_mut().resource_mut::<online::OnlineState>(),
            generation,
        );
        slash(&mut app, "/sit");
        let _ = receiver.try_recv().unwrap();
        app.update();
        assert!(
            app.world().resource::<Controls>().choices.autorun,
            "{generation:?}"
        );
    }
}
