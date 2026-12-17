#[test]
fn select_preview_profile_scope_excludes_secrets_and_isolates_logins() {
    let mut login = super::Login {
        protocol: eq_network::client::ServerProtocol::EqEmu,
        host: "example.invalid".into(),
        port: 5998,
        account: "synthetic".into(),
        password: zeroize::Zeroizing::new("first-secret".into()),
        server: "World".into(),
        character: "One".into(),
    };
    let original = super::location_scope(&login).unwrap();
    assert!(!original.contains("first-secret"));
    login.password = zeroize::Zeroizing::new("rotated-secret".into());
    assert_eq!(super::location_scope(&login).as_ref(), Some(&original));
    login.account = "other-account".into();
    assert_ne!(super::location_scope(&login).as_ref(), Some(&original));
    login.account = "synthetic".into();
    login.port = 5999;
    assert_ne!(super::location_scope(&login).as_ref(), Some(&original));
    login.port = 5998;
    login.host = "another.invalid".into();
    assert_ne!(super::location_scope(&login).as_ref(), Some(&original));
    login.host = "example.invalid".into();
    login.protocol = eq_network::client::ServerProtocol::Project1999;
    assert_ne!(super::location_scope(&login).as_ref(), Some(&original));
}

use super::*;

#[test]
fn spell_bridge_filters_lifecycle_and_tables_by_network_requirement() {
    use eq_client_core::spell_tables::{Binding, Context, Event, Policy, Stage, Table, Update};
    use eq_network::client::{ConnectionStage, SessionStatus};
    for policy in [Policy::Installed, Policy::Project1999] {
        let mut bridge = SpellBridge::new(Binding::new(policy));
        for event in [
            ClientEvent::Status(
                SessionStatus::new(ConnectionState::Connecting, "display").with_run_id(7),
            ),
            ClientEvent::Progress(ConnectionStage::ConnectingZone),
            ClientEvent::World(WorldEvent::SpellTable(Event::new(
                Context::new(7, 1, Stage::World),
                Update::Table(Table::Registration(Vec::new())),
            ))),
            ClientEvent::Status(SessionStatus::new(ConnectionState::Connecting, "legacy")),
        ] {
            assert_eq!(
                bridge.capture(&event).unwrap().is_some(),
                policy.requires_server_tables()
            );
        }
        if !policy.requires_server_tables() {
            assert_eq!(bridge.run_id, None);
            assert_eq!(bridge.attempt, 0);
        }
    }
}

#[test]
fn spell_bridge_captures_creation_binding_and_actual_attempt_order_before_enqueue() {
    use eq_client_core::spell_tables::{Binding, Fact, Policy};
    use eq_network::client::SessionStatus;
    let binding = Binding::new(Policy::Project1999);
    let mut bridge = SpellBridge::new(binding);
    let mut status =
        SessionStatus::new(ConnectionState::Connecting, "original display").with_run_id(7);
    status.session_id = "a display label, not hexadecimal".into();
    let first = bridge
        .capture(&ClientEvent::Status(status))
        .unwrap()
        .unwrap();
    let second = bridge
        .capture(&ClientEvent::Status(
            SessionStatus::new(ConnectionState::Connecting, "another display").with_run_id(8),
        ))
        .unwrap()
        .unwrap();
    assert_eq!(first.binding(), binding);
    assert_eq!(second.binding(), binding);
    assert!(matches!(
        first.fact(),
        Fact::RunStarted {
            run_id: 7,
            attempt: 1
        }
    ));
    assert!(matches!(
        second.fact(),
        Fact::RunStarted {
            run_id: 8,
            attempt: 2
        }
    ));
    let other = Binding::new(Policy::Project1999);
    assert_ne!(first.binding(), other);
    let mut installed = SpellBridge::new(Binding::new(Policy::Installed));
    assert!(
        installed
            .capture(&ClientEvent::Status(SessionStatus::new(
                ConnectionState::Connecting,
                "uninterpreted"
            )))
            .unwrap()
            .is_none()
    );
}

#[test]
fn a_busy_window_keeps_every_spell_fact_in_order() {
    use eq_client_core::spell_tables::{Binding, Fact, Policy};
    let binding = Binding::new(Policy::Project1999);
    let (sender, receiver, forward) = relay::tests::paused(1, 1_000);
    let (finished, completion) = mpsc::channel();
    let worker = thread::spawn(move || {
        forward();
        finished.send(()).unwrap();
    });
    let cancel = CancellationToken::default();
    sender
        .send(&cancel, WorldUpdate::Connection(Link::LoggingIn))
        .unwrap();
    let fact = binding.envelope(Fact::RunStarted {
        run_id: 7,
        attempt: 1,
    });
    // The window's queue is full; the fact waits behind it.
    sender
        .send(&cancel, WorldUpdate::SpellTable(fact.clone()))
        .unwrap();
    assert!(!cancel.is_cancelled());
    let wait = Duration::from_secs(5);
    assert!(matches!(
        receiver.recv_timeout(wait),
        Ok(WorldUpdate::Connection(Link::LoggingIn))
    ));
    assert!(matches!(
        receiver.recv_timeout(wait),
        Ok(WorldUpdate::SpellTable(got))
            if matches!(got.fact(), Fact::RunStarted { run_id: 7, attempt: 1 })
    ));
    drop(receiver);
    // Let the forwarder observe the closed window before checking cancellation.
    // Sending in a loop can hit the quota before the forwarder is scheduled.
    sender
        .send(&cancel, WorldUpdate::SpellTable(fact.clone()))
        .unwrap();
    completion.recv_timeout(wait).unwrap();
    worker.join().unwrap();
    sender.send(&cancel, WorldUpdate::SpellTable(fact)).unwrap();
    assert!(cancel.is_cancelled());
}

#[test]
fn spell_bridge_unknown_identity_does_not_abort_or_reuse_an_old_run() {
    use eq_client_core::spell_tables::{Binding, Fact, Policy};
    use eq_network::client::{ConnectionStage, SessionStatus};
    let mut bridge = SpellBridge::new(Binding::new(Policy::Project1999));
    bridge
        .capture(&ClientEvent::Status(
            SessionStatus::new(ConnectionState::Connecting, "known").with_run_id(7),
        ))
        .unwrap();
    let legacy = bridge
        .capture(&ClientEvent::Status(SessionStatus::new(
            ConnectionState::Connecting,
            "legacy non-hex label",
        )))
        .unwrap()
        .unwrap();
    assert!(matches!(legacy.fact(), Fact::RunUnavailable { attempt: 2 }));
    assert!(
        bridge
            .capture(&ClientEvent::Progress(ConnectionStage::ConnectingZone))
            .unwrap()
            .is_none()
    );
    let known = bridge
        .capture(&ClientEvent::Status(
            SessionStatus::new(ConnectionState::Connecting, "another label").with_run_id(8),
        ))
        .unwrap()
        .unwrap();
    assert!(matches!(
        known.fact(),
        Fact::RunStarted {
            run_id: 8,
            attempt: 3
        }
    ));
}

#[test]
fn full_event_queue_does_not_block_worker_shutdown() {
    let (sender, receiver) = relay::start_with(1, 1_000);
    sender
        .send(
            &CancellationToken::default(),
            WorldUpdate::Connection(Link::LoggingIn),
        )
        .unwrap();
    let (finished, completion) = mpsc::channel();
    let closed = Arc::new(AtomicBool::new(false));
    let closing = closed.clone();
    let worker = thread::spawn(move || {
        end_updates(sender, &closing);
        finished.send(()).unwrap();
    });
    // The receiver stays alive and full while the actual terminal path runs.
    let ended = completion.recv_timeout(Duration::from_secs(2));
    if ended.is_err() {
        drop(receiver);
        worker.join().unwrap();
        panic!("terminal notification blocked on an undrained event queue");
    }
    let owner = SessionWorker {
        cancel: CancellationToken::default(),
        worker: Some(worker),
        reason: Arc::new(Mutex::new(Some("The zone server stopped answering".into()))),
        closed,
        receive_clock: freshness::ReceiveBridge::default(),
        wake: eq_network::client::Wake::new(),
    };
    // The viewer finds the stream closed: the worker closed it, and its
    // own words say why.
    assert!(eq_client_render::Worker::closed(&owner));
    assert_eq!(
        eq_client_render::Worker::reason(&owner).as_deref(),
        Some("The zone server stopped answering")
    );
    drop(owner);
    // The end waited behind what the window had yet to take.
    let wait = Duration::from_secs(5);
    assert!(matches!(
        receiver.recv_timeout(wait),
        Ok(WorldUpdate::Connection(Link::LoggingIn))
    ));
    assert!(matches!(
        receiver.recv_timeout(wait),
        Ok(WorldUpdate::Connection(Link::Ended))
    ));
    assert!(matches!(
        receiver.recv_timeout(wait),
        Err(mpsc::RecvTimeoutError::Disconnected)
    ));
}

#[test]
fn failed_player_admission_maps_to_an_actionable_terminal_reason() {
    use eq_network::client::{ConnectionStage, PlayerAdmissionError};

    assert!(matches!(
        progress_update(ConnectionStage::Recording),
        WorldUpdate::Connection(Link::Entering)
    ));
    assert!(status_update(ConnectionState::Disconnected).is_none());
    assert_eq!(
        player_words(&RunError::PlayerAdmission(PlayerAdmissionError)),
        "The zone connected, but your character data could not be read. \
             Log in again to retry entering the character."
    );
}

#[test]
fn a_rejected_login_and_any_other_ending_read_in_the_librarys_words() {
    use eq_network::client::LoginError;

    assert_eq!(
        player_words(&RunError::Login(LoginError::InvalidCredentials)),
        "Login account or password was rejected"
    );
    assert_eq!(
        player_words(&RunError::Failed(anyhow::anyhow!(
            "the connection was lost"
        ))),
        "The session ended: the connection was lost"
    );
}

#[test]
fn a_transport_ending_shows_plain_words_and_keeps_the_diagnostic() {
    use eq_network::transport::SessionTermination;

    for (termination, diagnostic) in [
        (
            SessionTermination::PeerDisconnected { reason: None },
            "server closed the UDP session",
        ),
        (
            SessionTermination::PeerDisconnected { reason: Some(42) },
            "server closed the UDP session (reason code 42)",
        ),
        (
            SessionTermination::OutOfSession,
            "server no longer recognizes the UDP session",
        ),
    ] {
        let error = RunError::Terminated(termination);
        assert_eq!(player_words(&error), "Disconnected from the server");
        assert_eq!(format!("{error:#}"), diagnostic);
    }
}

#[test]
fn terminal_status_is_delivered_when_the_queue_has_room() {
    let (sender, receiver) = relay::start();
    let closed = AtomicBool::new(false);
    end_updates(sender, &closed);
    assert!(closed.load(Ordering::Acquire));
    let wait = Duration::from_secs(5);
    assert!(matches!(
        receiver.recv_timeout(wait),
        Ok(WorldUpdate::Connection(Link::Ended))
    ));
    assert!(matches!(
        receiver.recv_timeout(wait),
        Err(mpsc::RecvTimeoutError::Disconnected)
    ));
}

#[test]
fn terminal_status_does_not_require_a_receiver() {
    let (sender, receiver) = relay::start();
    drop(receiver);
    end_updates(sender, &AtomicBool::new(false));
}

#[test]
fn an_npcs_special_message_reads_as_its_kind_of_npc_line() {
    use eq_client_core::chat::{NPC_EMOTE, NPC_SAY, NPC_SHOUT};
    // A Titanium special message: the speak mode, the journal mode and
    // the language, the type, the target, the speaker, twelve unused
    // bytes, then the text.
    let special = |mode: u8, speaker: &[u8]| {
        let mut body = vec![mode, 0, 0];
        body.extend_from_slice(&10u32.to_le_bytes());
        body.extend_from_slice(&0u32.to_le_bytes());
        body.extend_from_slice(speaker);
        body.push(0);
        body.extend_from_slice(&[0; 12]);
        body.extend_from_slice(b"Welcome, traveler.\0");
        let event =
            eq_network::chat::parse_for(eq_network::GameDialect::Titanium, 0x2372, &body, false)
                .unwrap()
                .unwrap();
        chat_update(event)
    };
    let worded = |update| match update {
        Some(WorldUpdate::ServerMessage {
            string_id,
            arguments,
            message_type,
        }) => {
            // The type the server gave the line comes with it.
            assert_eq!(message_type, Some(10));
            Some((string_id, arguments))
        }
        _ => None,
    };
    let named = |id| Some((id, vec!["Quest giver".into(), "Welcome, traveler.".into()]));
    assert_eq!(worded(special(1, b"Quest giver")), named(NPC_SAY));
    assert_eq!(worded(special(2, b"Quest giver")), named(NPC_SHOUT));
    assert_eq!(worded(special(4, b"Quest giver")), named(NPC_EMOTE));
    // A word to the group is a group line under its speaker's name.
    let Some(WorldUpdate::Chat(group)) = special(5, b"Quest giver") else {
        panic!("a group line");
    };
    assert_eq!(
        (group.channel, group.sender.as_deref()),
        (
            eq_client_core::chat::ChannelName::Group,
            Some("Quest giver")
        )
    );
    // A plain server line reads as its text.
    let Some(WorldUpdate::Chat(plain)) = special(0, b"") else {
        panic!("a plain line");
    };
    assert_eq!(
        (plain.channel, plain.sender, plain.message.text.as_str()),
        (
            eq_client_core::chat::ChannelName::System,
            None,
            "Welcome, traveler."
        )
    );
}

#[test]
fn pet_response_packets_preserve_received_strings_arguments_and_category() {
    for (string_id, arguments) in [
        (488_u32, vec!["57.25"]),
        (554, vec!["Synthetic pet", "1132"]),
        (5501, vec!["Synthetic pet", "Synthetic target"]),
    ] {
        let mut packet = vec![0; 4];
        packet.extend_from_slice(&string_id.to_le_bytes());
        packet.extend_from_slice(&337_u32.to_le_bytes());
        for argument in &arguments {
            packet.extend_from_slice(argument.as_bytes());
            packet.push(0);
        }
        packet.push(0);
        let event =
            eq_network::chat::parse_for(eq_network::GameDialect::Titanium, 0x5a48, &packet, false)
                .unwrap()
                .unwrap();
        let Some(WorldUpdate::ServerMessage {
            string_id: received,
            arguments: received_arguments,
            message_type,
        }) = chat_update(event)
        else {
            panic!("a pet response remains a received string-table message");
        };
        assert_eq!(received, string_id);
        assert_eq!(
            received_arguments,
            arguments
                .into_iter()
                .map(eq_client_core::chat::RichText::from)
                .collect::<Vec<_>>()
        );
        assert_eq!(message_type, Some(337));
    }
}

#[test]
fn ready_progress_keeps_the_just_delivered_admission_snapshot() {
    use eq_network::client::ConnectionStage;
    assert!(matches!(
        progress_update(ConnectionStage::Ready),
        WorldUpdate::Connection(Link::Connected)
    ));
    assert!(matches!(
        progress_update(ConnectionStage::ConnectingZone),
        WorldUpdate::Connection(Link::Entering)
    ));
    assert!(matches!(
        progress_update(ConnectionStage::Authenticating),
        WorldUpdate::Connection(Link::LoggingIn)
    ));
}

#[test]
fn identity_fields_are_short_ascii() {
    assert_eq!(
        super::identity_field(Some("Пользователь".into()), "PLAYER"),
        "PLAYER"
    );
    assert_eq!(
        super::identity_field(Some("DESKTOP-ABCDEFGHIJK".into()), "EQCLIENT"),
        "DESKTOP-ABCDEFG"
    );
    assert_eq!(super::identity_field(None, "EQCLIENT"), "EQCLIENT");
}

/// A controlled live producer uses the exact same infallible callback registered
/// with Client; it performs no login, transport receive or gameplay operation.
fn worker_with_receive_clock() -> (SessionWorker, mpsc::Sender<()>) {
    let receive_clock = freshness::ReceiveBridge::default();
    let producer = receive_clock.clone();
    let (release, released) = mpsc::channel();
    let (ready, started) = mpsc::channel();
    let worker = thread::spawn(move || {
        let _exit = producer.on_exit();
        producer.observer()(eq_network::client::TransportFreshness {
            run_id: 31,
            clock: eq_network::client::ReceiveClock::Active {
                session_id: 7,
                received_at: std::time::Instant::now(),
            },
        });
        ready.send(()).unwrap();
        released.recv().unwrap();
    });
    started.recv_timeout(Duration::from_secs(2)).unwrap();
    (
        SessionWorker {
            cancel: CancellationToken::default(),
            worker: Some(worker),
            reason: Arc::new(Mutex::new(None)),
            closed: Arc::new(AtomicBool::new(false)),
            receive_clock,
            wake: eq_network::client::Wake::new(),
        },
        release,
    )
}

#[test]
fn worker_receive_getter_requires_a_live_uncancelled_unclosed_producer() {
    use eq_client_render::Worker;
    for ending in 0..4 {
        let (mut owner, release) = worker_with_receive_clock();
        let clock = owner.transport_freshness().unwrap();
        assert_eq!((clock.run_id, clock.session_id), (31, 7));
        assert!(clock.age_at(Some(8), clock.received_at).is_none());
        match ending {
            0 => owner.stop(),
            1 => owner.closed.store(true, Ordering::Release),
            2 => owner.cancel.cancel(),
            _ => {
                release.send(()).unwrap();
                owner.worker.take().unwrap().join().unwrap();
            }
        }
        assert!(owner.transport_freshness().is_none());
        assert!(owner.receive_clock.latest().is_none());
        if ending < 3 {
            release.send(()).unwrap();
        }
        drop(owner);
    }
}
