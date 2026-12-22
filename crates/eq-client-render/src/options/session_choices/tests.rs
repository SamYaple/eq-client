use super::*;
use crate::online::{OnlineState, testing};
use eq_client_core::SpellbookCommand;
use eq_client_core::movement::MotionAnswer;
use eq_client_core::stamp::Stamped;
use eq_client_core::{WorldEvent, WorldUpdate, ZoneOffer, ZoneRejection, options::Level};
use eq_client_core::{ZoningAnswer, stamp::Admitted};
use std::sync::{Mutex, mpsc};

fn choose_casting(app: &mut App, enabled: bool) {
    app.world_mut()
        .resource_mut::<super::super::OptionsState>()
        .options
        .qol
        .set(Fix::ActWhileCasting, enabled);
}

fn courtesy_held(app: &App) -> bool {
    app.world()
        .resource::<OnlineState>()
        .world()
        .casting()
        .holds_courtesy()
}

fn next_casting(receiver: &mpsc::Receiver<ClientCommand>) -> (u64, u64, bool) {
    receiver
        .try_iter()
        .find_map(|command| match command {
            ClientCommand::Casting(Stamped {
                stamp,
                command:
                    eq_client_core::CastCommand::SetOptions {
                        request_id,
                        act_while_casting,
                    },
            }) => Some((stamp.session_id, request_id, act_while_casting)),
            _ => None,
        })
        .expect("an absolute local casting choice, not a spell cast")
}

fn casting_application(app: &mut App, session_id: u64, request_id: u64, enabled: bool) {
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::CastAnswer(Admitted {
            session_id,
            event: eq_client_core::CastAnswer::OptionsApplied {
                request_id,
                options: eq_client_core::CastingOptions {
                    act_while_casting: enabled,
                },
            },
        })],
    );
}

fn casting_fixture(capacity: usize) -> (App, mpsc::Receiver<ClientCommand>) {
    let (mut app, receiver) = fixture(capacity);
    testing::spell(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        eq_client_core::SpellUpdate::Began {
            caster_id: 7,
            spell_id: 42,
            duration_ms: 10000,
        },
    );
    choose_casting(&mut app, true);
    (app, receiver)
}

#[test]
fn casting_choice_waits_for_application_and_a_refused_toggle_keeps_prior_state() {
    let (mut app, receiver) = casting_fixture(8);
    app.update();
    let (admission, id, enabled) = next_casting(&receiver);
    assert_eq!((admission, enabled), (1, true));
    assert!(courtesy_held(&app));
    casting_application(&mut app, admission, id, true);
    app.update();
    assert!(!courtesy_held(&app));
    assert!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .casting()
            .holds_actions()
    );
    choose_casting(&mut app, false);
    app.update();
    let (_, id, enabled) = next_casting(&receiver);
    assert!(!enabled);
    assert!(courtesy_held(&app));
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::CastAnswer(Admitted {
            session_id: admission,
            event: eq_client_core::CastAnswer::OptionsRefused {
                request_id: id,
                reason: "Refused".into(),
            },
        })],
    );
    app.update();
    assert!(courtesy_held(&app));
    choose_casting(&mut app, true);
    app.update();
    assert!(
        !courtesy_held(&app),
        "previous acknowledged setting survived refusal"
    );
    testing::admit(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        2,
        testing::player(7),
    );
    app.update();
    assert!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .casting_options_result()
            .is_none()
    );
    assert_eq!(next_casting(&receiver).0, 2);
}

#[test]
fn a_full_queue_does_not_drop_the_latest_casting_choice_or_enable_it_optimistically() {
    let (mut app, receiver) = casting_fixture(1);
    set_run_speed(&mut app, 120);
    app.update();
    assert!(courtesy_held(&app));
    assert!(matches!(receiver.try_recv(), Ok(ClientCommand::Motion(_))));
    app.update();
    assert!(matches!(
        receiver.try_recv(),
        Ok(ClientCommand::Spellbook(_))
    ));
    app.update();
    assert!(matches!(receiver.try_recv(), Ok(ClientCommand::Setting(_))));
    app.update();
    let (session, id, enabled) = next_casting(&receiver);
    assert!(enabled);
    assert!(courtesy_held(&app));
    casting_application(&mut app, session, id, enabled);
    app.update();
    assert!(!courtesy_held(&app));
}

fn set_run_speed(app: &mut App, percent: u16) {
    app.world_mut()
        .resource_mut::<super::super::OptionsState>()
        .options
        .set_level(Level::RunSpeed, percent);
}

fn fixture(capacity: usize) -> (App, std::sync::mpsc::Receiver<ClientCommand>) {
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    let (sender, receiver) = std::sync::mpsc::sync_channel(capacity);
    let mut app = App::new();
    app.insert_resource(online)
        .init_resource::<super::super::OptionsState>()
        .init_resource::<MovementSync>()
        .insert_resource(crate::outbox::Outbox::new(Some(sender)))
        .add_systems(Update, tell);
    (app, receiver)
}

#[test]
fn full_queues_retry_current_choices_and_each_admission_is_initialized() {
    let (mut app, receiver) = fixture(1);
    set_run_speed(&mut app, 120);
    app.update();
    // Change the preference while an older choice occupies the queue.
    set_run_speed(&mut app, 140);
    app.update();
    let ClientCommand::Motion(Stamped {
        stamp: Stamp { session_id: 1, .. },
        command:
            MotionCommand::Options {
                request_id,
                options,
                ..
            },
    }) = receiver.try_recv().unwrap()
    else {
        panic!("initial speed choice");
    };
    assert_eq!(options.run_speed_multiplier.percent(), 120);
    app.update();
    // The queued speed choice must resolve before the next one is sent.
    assert!(matches!(
        receiver.try_recv().unwrap(),
        ClientCommand::Spellbook(Stamped {
            command: SpellbookCommand::SetOptions {
                memorize_without_sitting: false,
                ..
            },
            ..
        })
    ));
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [eq_client_core::WorldEvent::MotionAnswer(Admitted {
            session_id: 1,
            event: MotionAnswer::OptionsApplied {
                request_id,
                options,
            },
        })],
    );
    app.update();
    assert!(
        matches!(receiver.try_recv().unwrap(), ClientCommand::Motion(Stamped { stamp: Stamp { session_id: 1, .. }, command: MotionCommand::Options { options, .. } }) if options.run_speed_multiplier.percent() == 140)
    );
    app.update();
    assert!(matches!(
        receiver.try_recv().unwrap(),
        ClientCommand::Setting(Stamped {
            command: SettingCommand::ListPolls { enabled: false, .. },
            ..
        })
    ));
    app.update();
    assert!(receiver.try_recv().is_err());
    testing::admit(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        2,
        testing::player(7),
    );
    app.update();
    assert!(
        matches!(receiver.try_recv().unwrap(), ClientCommand::Motion(Stamped { stamp: Stamp { session_id: 2, .. }, command: MotionCommand::Options { options, .. } }) if options.run_speed_multiplier.percent() == 140)
    );
}

#[test]
fn a_transfer_refused_in_one_receive_batch_retries_a_discarded_application() {
    resync_after_refused_transfer(true);
}

#[test]
fn a_transfer_refused_in_one_receive_batch_retries_an_ignored_refusal() {
    resync_after_refused_transfer(false);
}

fn receive_fixture(
    online: OnlineState,
) -> (
    App,
    mpsc::Sender<WorldUpdate>,
    mpsc::Receiver<ClientCommand>,
) {
    use crate::systems::{Stage, configure_stages, receive_world};
    use bevy::mesh::skinning::SkinnedMeshInverseBindposes;

    let (updates, incoming) = mpsc::channel();
    let (sender, commands) = mpsc::sync_channel(8);
    let mut app = crate::testing::app();
    app.insert_resource(online)
        .insert_resource(crate::online::Updates(Mutex::new(Some(incoming))))
        .insert_resource(crate::outbox::Outbox::new(Some(sender)))
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<StandardMaterial>>()
        .init_resource::<Assets<SkinnedMeshInverseBindposes>>();
    configure_stages(&mut app);
    app.add_systems(Update, (receive_world(), tell.in_set(Stage::Input)));
    (app, updates, commands)
}

fn refused_transfer(session_id: u64) -> [WorldEvent; 2] {
    [
        WorldEvent::ZoneTransfer(ZoneOffer {
            zone_id: 2,
            instance_id: 0,
            position: eq_client_core::WorldPosition::default(),
            reason: 0,
            to_bind: false,
            solicited: true,
        }),
        WorldEvent::ZoningAnswer(Admitted {
            session_id,
            event: ZoningAnswer::TransferRejected {
                reason: ZoneRejection::Cancelled,
            },
        }),
    ]
}

fn resync_after_refused_transfer(applied_before_transfer: bool) {
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    let (mut app, updates, commands) = receive_fixture(online);
    app.world_mut()
        .resource_mut::<super::super::OptionsState>()
        .options
        .qol
        .set(Fix::Fly, true);
    let option_command = || {
        commands
            .try_iter()
            .find_map(|command| match command {
                ClientCommand::Motion(Stamped {
                    stamp: Stamp { session_id: 1, .. },
                    command:
                        MotionCommand::Options {
                            request_id,
                            options,
                            ..
                        },
                }) => Some((request_id, options)),
                _ => None,
            })
            .expect("movement choice for the current admission")
    };
    app.update();
    let (original, wanted) = option_command();
    assert!(wanted.fly);
    let applied = |request_id| {
        WorldEvent::MotionAnswer(Admitted {
            session_id: 1,
            event: MotionAnswer::OptionsApplied {
                request_id,
                options: wanted,
            },
        })
    };
    let original_reply = || {
        if applied_before_transfer {
            applied(original)
        } else {
            WorldEvent::MotionAnswer(Admitted {
                session_id: 1,
                event: MotionAnswer::OptionsRefused {
                    request_id: original,
                    reason: "Changing zones".into(),
                },
            })
        }
    };
    let [offer, rejected] = refused_transfer(1);
    let batch = if applied_before_transfer {
        [original_reply(), offer, rejected]
    } else {
        [offer, original_reply(), rejected]
    };
    for event in batch {
        updates.send(WorldUpdate::Game(event)).unwrap();
    }
    app.update();
    let world = app.world().resource::<OnlineState>().world();
    assert_eq!(world.session_id(), Some(1));
    assert!(world.in_world());
    assert!(world.movement_options_result().is_none());
    let (retry, options) = option_command();
    assert_ne!(retry, original);
    assert_eq!(options, wanted);
    let usable = |app: &App| {
        app.world()
            .resource::<MovementSync>()
            .usable(Some(1), wanted)
    };
    assert_eq!(usable(&app), None);

    updates.send(WorldUpdate::Game(original_reply())).unwrap();
    app.update();
    assert_eq!(usable(&app), None);
    updates.send(WorldUpdate::Game(applied(retry))).unwrap();
    app.update();
    assert_eq!(usable(&app), Some(wanted));
}

#[test]
fn ordinary_movement_needs_no_option_receipt_after_a_refused_transfer() {
    let mut online = OnlineState::new(true);
    let capabilities: Vec<_> = Capability::ALL
        .into_iter()
        .filter(|capability| *capability != Capability::GameplayDepartures)
        .collect();
    testing::news(
        &mut online,
        [WorldEvent::Entered {
            capabilities,
            choices: Vec::new(),
            session_id: 3,
            zone: "qeytoqrg".into(),
            player: Box::new(testing::player(7)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }],
    );
    testing::connect(&mut online, true);
    let (mut app, updates, commands) = receive_fixture(online);
    {
        let mut state = app.world_mut().resource_mut::<super::super::OptionsState>();
        state.options.set_level(Level::RunSpeed, 140);
        for fix in [Fix::Fly, Fix::MemorizeWhileStanding] {
            state.options.qol.set(fix, true);
        }
    }
    app.update();
    let check_ordinary_policy = |app: &App| {
        let world = app.world().resource::<OnlineState>().world();
        assert!(world.in_world());
        assert_eq!(world.session_id(), Some(3));
        let wanted = eq_client_core::movement::offered_options(
            &app.world()
                .resource::<super::super::OptionsState>()
                .options
                .qol,
            world,
        );
        assert_eq!(wanted, MovementOptions::default());
        let sync = app.world().resource::<MovementSync>();
        assert_eq!(sync.usable(Some(3), wanted), Some(wanted));
        assert_eq!(sync.next_id, 0, "no movement option submission attempted");
        assert!(!commands.try_iter().any(|command| matches!(
            command,
            ClientCommand::Motion(Stamped {
                command: MotionCommand::Options { .. },
                ..
            }) | ClientCommand::Spellbook(Stamped {
                command: SpellbookCommand::SetOptions { .. },
                ..
            })
        )));
    };
    check_ordinary_policy(&app);

    for event in refused_transfer(3) {
        updates.send(WorldUpdate::Game(event)).unwrap();
    }
    app.update();
    check_ordinary_policy(&app);
}

#[test]
fn unanswered_fly_choice_resubmits_latest_policy_and_waits_for_its_reply() {
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    let (sender, commands) = mpsc::sync_channel(8);
    let outbox = crate::outbox::Outbox::new(Some(sender));
    let mut sync = MovementSync::default();
    let normal = MovementOptions::default();
    let fly = MovementOptions {
        fly: true,
        ..normal
    };
    let start = Instant::now();
    let deadline = start + REPLY_TIMEOUT;
    let queued = |wanted, now| {
        let ClientCommand::Motion(Stamped {
            stamp: Stamp {
                session_id: 1,
                created,
            },
            command:
                MotionCommand::Options {
                    request_id,
                    options,
                },
        }) = commands.try_recv().unwrap()
        else {
            panic!("movement choice for the current admission");
        };
        assert_eq!(options, wanted);
        assert_eq!(created, now);
        request_id
    };

    sync.tell(online.world(), &outbox, fly, start);
    let original = queued(fly, start);
    assert_eq!(sync.usable(Some(1), fly), None);
    sync.tell(
        online.world(),
        &outbox,
        normal,
        deadline.checked_sub(Duration::from_millis(1)).unwrap(),
    );
    assert!(commands.try_recv().is_err());
    assert_eq!(sync.usable(Some(1), normal), None);

    // The first choice could have enabled flight already. Returning to
    // the last acknowledged setting still requires a worker reply.
    sync.tell(online.world(), &outbox, normal, deadline);
    let replacement = queued(normal, deadline);
    assert_ne!(replacement, original);
    let report = sync.report(Some(1), normal, deadline + Duration::from_millis(10));
    assert_eq!(report["pending"]["request_id"], json!(replacement));
    assert_eq!(report["pending"]["age_ms"], json!(10));
    assert_eq!(report["last_settlement"]["request_id"], json!(original));
    assert_eq!(report["last_settlement"]["status"], "reply_timeout");
    assert_eq!(report["waiting_for_policy"], true);
    assert!(report["applied"].is_null());

    let applied = |session_id, request_id, options| {
        WorldEvent::MotionAnswer(Admitted {
            session_id,
            event: MotionAnswer::OptionsApplied {
                request_id,
                options,
            },
        })
    };
    for feedback in [applied(1, original, fly), applied(2, replacement, normal)] {
        testing::news(&mut online, [feedback]);
        sync.tell(online.world(), &outbox, normal, deadline);
        assert_eq!(sync.usable(Some(1), normal), None);
        assert!(commands.try_recv().is_err());
    }
    testing::news(
        &mut online,
        [WorldEvent::MotionAnswer(Admitted {
            session_id: 1,
            event: MotionAnswer::OptionsRefused {
                request_id: replacement,
                reason: "Expired".into(),
            },
        })],
    );
    sync.tell(online.world(), &outbox, normal, deadline);
    assert_eq!(sync.usable(Some(1), normal), None);
    assert!(commands.try_recv().is_err());
    let retry_at = deadline + Duration::from_secs(1);
    sync.tell(online.world(), &outbox, normal, retry_at);
    let retry = queued(normal, retry_at);
    testing::news(&mut online, [applied(1, retry, normal)]);
    sync.tell(online.world(), &outbox, normal, retry_at);
    assert_eq!(sync.usable(Some(1), normal), Some(normal));
    assert!(commands.try_recv().is_err());

    let fresh_start = retry_at + Duration::from_millis(1);
    sync.tell(online.world(), &outbox, fly, fresh_start);
    let fresh = queued(fly, fresh_start);
    testing::news(&mut online, [applied(1, fresh, fly)]);
    // A matching result already in the world wins over the deadline.
    sync.tell(online.world(), &outbox, fly, fresh_start + REPLY_TIMEOUT);
    assert_eq!(sync.usable(Some(1), fly), Some(fly));
    assert!(commands.try_recv().is_err());
}

#[test]
fn unanswered_speed_choices_keep_motion_at_the_lowest_possible_pace() {
    use eq_client_core::movement::RunSpeedMultiplier;

    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    let (sender, commands) = mpsc::sync_channel(8);
    let outbox = crate::outbox::Outbox::new(Some(sender));
    let mut sync = MovementSync::default();
    let options = |percent| MovementOptions {
        run_speed_multiplier: RunSpeedMultiplier::from_percent(percent).unwrap(),
        ..MovementOptions::default()
    };
    let (low, middle, high) = (options(100), options(120), options(140));
    let submit = |sync: &mut MovementSync, online: &OnlineState, wanted, now| {
        sync.tell(online.world(), &outbox, wanted, now);
        let ClientCommand::Motion(Stamped {
            command:
                MotionCommand::Options {
                    request_id,
                    options,
                    ..
                },
            ..
        }) = commands.try_recv().unwrap()
        else {
            panic!("movement choice");
        };
        assert_eq!(options, wanted);
        request_id
    };
    let acknowledge = |online: &mut OnlineState, request_id, options| {
        testing::news(
            online,
            [WorldEvent::MotionAnswer(Admitted {
                session_id: 1,
                event: MotionAnswer::OptionsApplied {
                    request_id,
                    options,
                },
            })],
        );
    };
    let start = Instant::now();
    let first = submit(&mut sync, &online, high, start);
    acknowledge(&mut online, first, high);
    let expired = submit(&mut sync, &online, low, start);
    assert_eq!(sync.usable(Some(1), low), Some(low));

    submit(&mut sync, &online, middle, start + REPLY_TIMEOUT);
    assert_eq!(sync.applied, None);
    assert_eq!(sync.usable(Some(1), middle), Some(low));
    let final_at = start + REPLY_TIMEOUT * 2;
    let replacement = submit(&mut sync, &online, high, final_at);
    assert_eq!(sync.usable(Some(1), high), Some(low));

    acknowledge(&mut online, expired, low);
    sync.tell(online.world(), &outbox, high, final_at);
    assert_eq!(sync.usable(Some(1), high), Some(low));
    assert!(commands.try_recv().is_err());
    acknowledge(&mut online, replacement, high);
    sync.tell(online.world(), &outbox, high, final_at);
    assert_eq!(sync.usable(Some(1), high), Some(high));
    assert_eq!(sync.conservative, None);
}

/// The movement options a queued command asks for, with its request id.
fn asked(command: &ClientCommand) -> Option<(u64, MovementOptions)> {
    match command {
        ClientCommand::Motion(Stamped {
            command:
                MotionCommand::Options {
                    request_id,
                    options,
                },
            ..
        }) => Some((*request_id, *options)),
        _ => None,
    }
}

#[test]
fn only_matching_worker_feedback_updates_speed_and_refusals_retry_with_a_new_id() {
    let (mut app, receiver) = fixture(8);
    app.update();
    let normal = MovementOptions::default();
    let applied = |app: &App| app.world().resource::<MovementSync>().applied;
    let usable = |app: &App, wanted| {
        app.world()
            .resource::<MovementSync>()
            .usable(Some(1), wanted)
    };
    assert_eq!(applied(&app), Some(normal));
    assert!(!receiver.try_iter().any(|command| asked(&command).is_some()));
    set_run_speed(&mut app, 120);
    app.update();
    let (request_id, options) = asked(&receiver.try_recv().unwrap()).expect("policy request");
    assert_eq!(usable(&app, options), Some(normal));
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [eq_client_core::WorldEvent::MotionAnswer(Admitted {
            session_id: 99,
            event: MotionAnswer::OptionsApplied {
                request_id,
                options,
            },
        })],
    );
    app.update();
    assert_eq!(usable(&app, options), Some(normal));
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [eq_client_core::WorldEvent::MotionAnswer(Admitted {
            session_id: 1,
            event: MotionAnswer::OptionsApplied {
                request_id: request_id + 1,
                options,
            },
        })],
    );
    app.update();
    assert_eq!(usable(&app, options), Some(normal));
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [eq_client_core::WorldEvent::MotionAnswer(Admitted {
            session_id: 1,
            event: MotionAnswer::OptionsRefused {
                request_id,
                reason: "Expired".into(),
            },
        })],
    );
    app.update();
    assert_eq!(applied(&app), Some(normal));
    assert_eq!(usable(&app, options), Some(normal));
    assert!(receiver.try_recv().is_err());
    app.world_mut().resource_mut::<MovementSync>().retry_after = None;
    app.update();
    let (retry, options) = asked(&receiver.try_recv().unwrap()).expect("retry");
    assert_ne!(retry, request_id);
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [eq_client_core::WorldEvent::MotionAnswer(Admitted {
            session_id: 1,
            event: MotionAnswer::OptionsApplied {
                request_id: retry,
                options,
            },
        })],
    );
    app.update();
    assert_eq!(applied(&app), Some(options));
    assert_eq!(usable(&app, options), Some(options));
    assert_eq!(
        app.world()
            .resource::<MovementSync>()
            .usable(Some(99), options),
        None
    );
    set_run_speed(&mut app, 100);
    app.update();
    assert_eq!(applied(&app), Some(options));
    assert_eq!(usable(&app, normal), Some(normal));
    assert_eq!(
        asked(&receiver.try_recv().unwrap()).map(|(_, options)| options),
        Some(normal)
    );
    // Returning the slider upward while the lower choice is in flight
    // cannot let a movement sample overtake the worker's lower budget.
    set_run_speed(&mut app, 120);
    app.update();
    assert_eq!(applied(&app), Some(options));
    assert_eq!(usable(&app, options), Some(normal));
    assert!(receiver.try_recv().is_err());
}

#[test]
fn disabling_poll_replies_can_reach_the_session_while_dead() {
    let (mut app, receiver) = fixture(8);
    app.world_mut()
        .resource_mut::<super::super::OptionsState>()
        .options
        .qol
        .set(Fix::AnswerListPolls, true);
    app.update();
    assert!(receiver.try_iter().any(|command| matches!(
        command,
        ClientCommand::Setting(Stamped {
            command: SettingCommand::ListPolls { enabled: true, .. },
            ..
        })
    )));
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [eq_client_core::WorldEvent::Death(eq_client_core::Death {
            spawn_id: 7,
            killer_id: 9,
            corpse_id: 7,
            bind_zone_id: 0,
            corpse_name: None,
        })],
    );
    app.world_mut()
        .resource_mut::<super::super::OptionsState>()
        .options
        .qol
        .set(Fix::AnswerListPolls, false);
    app.update();
    assert!(receiver.try_iter().any(|command| matches!(
        command,
        ClientCommand::Setting(Stamped {
            command: SettingCommand::ListPolls { enabled: false, .. },
            ..
        })
    )));
}

fn casting_with_book_choice(posture: Option<eq_client_core::PostureState>, no_sit: bool) -> App {
    let (mut app, receiver) = casting_fixture(8);
    if let Some(posture) = posture {
        testing::news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [WorldEvent::Posture {
                spawn_id: 7,
                posture,
            }],
        );
    }
    app.world_mut()
        .resource_mut::<super::super::OptionsState>()
        .options
        .qol
        .set(Fix::MemorizeWhileStanding, no_sit);
    app.update();
    let commands: Vec<_> = receiver.try_iter().collect();
    assert!(
        commands.iter().any(|command| matches!(command,
            ClientCommand::Spellbook(Stamped {
                stamp: Stamp { session_id: 1, .. },
                command: SpellbookCommand::SetOptions { memorize_without_sitting, .. },
            }) if *memorize_without_sitting == no_sit
        )),
        "expected the submitted book preference: {commands:?}"
    );
    let id = commands
        .iter()
        .find_map(|command| match command {
            ClientCommand::Casting(Stamped {
                stamp: Stamp { session_id: 1, .. },
                command:
                    eq_client_core::CastCommand::SetOptions {
                        request_id,
                        act_while_casting: true,
                    },
            }) => Some(*request_id),
            _ => None,
        })
        .expect("the separate casting choice");
    casting_application(&mut app, 1, id, true);
    app.update();
    let world = app.world().resource::<OnlineState>().world();
    assert_eq!(world.posture(7), posture);
    assert!(!courtesy_held(&app));
    assert!(world.casting().holds_actions());
    assert!(crate::spellbook::action_pending(world));
    app
}

#[test]
fn book_cast_standing_memorize_waits_without_the_no_sit_choice() {
    let app = casting_with_book_choice(Some(eq_client_core::PostureState::Standing), false);
    assert!(crate::spellbook::memorize_pending(
        app.world().resource::<OnlineState>().world()
    ));
}

#[test]
fn book_cast_standing_memorize_waits_for_application_even_after_enqueue() {
    let app = casting_with_book_choice(Some(eq_client_core::PostureState::Standing), true);
    assert!(crate::spellbook::memorize_pending(
        app.world().resource::<OnlineState>().world()
    ));
}

#[test]
fn book_cast_standing_scribe_stays_held_with_either_preference() {
    for no_sit in [false, true] {
        let app = casting_with_book_choice(Some(eq_client_core::PostureState::Standing), no_sit);
        assert!(crate::spellbook::scribe_pending(
            app.world().resource::<OnlineState>().world()
        ));
    }
}

#[test]
fn book_cast_sitting_releases_both_manual_actions() {
    for no_sit in [false, true] {
        let app = casting_with_book_choice(Some(eq_client_core::PostureState::Sitting), no_sit);
        let world = app.world().resource::<OnlineState>().world();
        assert!(!crate::spellbook::memorize_pending(world));
        assert!(!crate::spellbook::scribe_pending(world));
    }
}

#[test]
fn book_cast_unknown_posture_does_not_count_as_seated() {
    let app = casting_with_book_choice(None, false);
    let world = app.world().resource::<OnlineState>().world();
    assert!(crate::spellbook::memorize_pending(world));
    assert!(crate::spellbook::scribe_pending(world));
}

fn book_choice_id(receiver: &mpsc::Receiver<ClientCommand>, expected: bool) -> u64 {
    receiver
        .try_iter()
        .find_map(|command| match command {
            ClientCommand::Spellbook(Stamped {
                stamp: Stamp { session_id: 1, .. },
                command:
                    SpellbookCommand::SetOptions {
                        request_id,
                        memorize_without_sitting,
                    },
            }) => {
                assert_eq!(memorize_without_sitting, expected);
                Some(request_id)
            }
            _ => None,
        })
        .expect("submitted book preference")
}

fn book_reply(app: &mut App, session_id: u64, request_id: u64, value: Option<bool>) {
    use eq_client_core::{SpellbookAnswer, SpellbookOptions};
    let event = match value {
        Some(memorize_without_sitting) => SpellbookAnswer::OptionsApplied {
            request_id,
            options: SpellbookOptions {
                memorize_without_sitting,
            },
        },
        None => SpellbookAnswer::OptionsRefused {
            request_id,
            reason: "Refused".into(),
        },
    };
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::SpellbookAnswer(Admitted { session_id, event })],
    );
}

fn standing_cast_with_no_sit_request() -> (App, mpsc::Receiver<ClientCommand>, u64) {
    let (mut app, receiver) = casting_fixture(8);
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Posture {
            spawn_id: 7,
            posture: eq_client_core::PostureState::Standing,
        }],
    );
    app.world_mut()
        .resource_mut::<super::super::OptionsState>()
        .options
        .qol
        .set(Fix::MemorizeWhileStanding, true);
    app.update();
    let request_id = book_choice_id(&receiver, true);
    let (session, id, enabled) = next_casting(&receiver);
    assert_eq!((session, enabled), (1, true));
    casting_application(&mut app, session, id, enabled);
    (app, receiver, request_id)
}

fn assert_standing_book_hold(app: &App, held: bool) {
    let world = app.world().resource::<OnlineState>().world();
    assert_eq!(crate::spellbook::memorize_pending(world), held);
    assert!(crate::spellbook::scribe_pending(world));
    assert!(crate::spellbook::action_pending(world));
    assert!(world.casting().holds_actions());
    assert!(!world.casting().holds_courtesy());
}

#[test]
fn book_cast_only_matching_application_releases_standing_memorize() {
    let (mut app, receiver, id) = standing_cast_with_no_sit_request();
    assert_standing_book_hold(&app, true);
    book_reply(&mut app, 2, id, Some(true));
    book_reply(&mut app, 1, id + 1, Some(true));
    assert_standing_book_hold(&app, true);
    book_reply(&mut app, 1, id, Some(true));
    assert_standing_book_hold(&app, false);
    app.world_mut()
        .resource_mut::<super::super::OptionsState>()
        .options
        .qol
        .set(Fix::MemorizeWhileStanding, false);
    app.update();
    let disable = book_choice_id(&receiver, false);
    assert!(disable > id);
    assert_standing_book_hold(&app, true);
    book_reply(&mut app, 1, id, Some(true));
    assert_standing_book_hold(&app, true);
    book_reply(&mut app, 1, disable, Some(false));
    assert_standing_book_hold(&app, true);
}

#[test]
fn book_cast_refused_or_mismatched_no_sit_answer_cannot_release_memorize() {
    for value in [None, Some(false)] {
        let (mut app, _receiver, id) = standing_cast_with_no_sit_request();
        book_reply(&mut app, 1, id, value);
        book_reply(&mut app, 1, id, Some(true));
        assert_standing_book_hold(&app, true);
    }
}
