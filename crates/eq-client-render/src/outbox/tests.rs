use super::*;
use eq_client_core::CastCommand;
use eq_client_core::PostureCommand;
use eq_client_core::buffs::BuffCommand;
use eq_client_core::chat::ChatCommand;
use eq_client_core::tradeskills::ContainerCommand;
use eq_client_core::{ClientCommand, stamp::Stamped};
use eq_client_core::{OutboundChat, WorldEvent, WorldUpdate, world::NoSpells};
use std::time::Instant;

fn admitted(capabilities: Vec<Capability>) -> ClientWorld {
    admitted_with(capabilities, Vec::new())
}

/// An admission that offers some things and leaves others to the player.
fn admitted_with(capabilities: Vec<Capability>, choices: Vec<Capability>) -> ClientWorld {
    let mut world = ClientWorld::default();
    for update in [
        WorldUpdate::Game(WorldEvent::Entered {
            capabilities,
            choices,
            session_id: 4,
            zone: "qeytoqrg".into(),
            player: Box::new(crate::preview::player(
                eq_client_core::WorldPosition::default(),
                [None; 8],
            )),
            far_clip: None,
            spell_landing_flag: None,
            zone_id: 0,
        }),
        WorldUpdate::Connection(eq_client_core::world::Link::Connected),
    ] {
        world.apply(&update, Instant::now(), &NoSpells);
    }
    world
}

fn say() -> ClientCommand {
    ClientCommand::SendChat(OutboundChat::Say("Hail".into()))
}

#[test]
fn only_the_scoped_facade_stamps_chat_and_native_sends_keep_the_legacy_api() {
    let (queue, received) = std::sync::mpsc::sync_channel(4);
    let outbox = Outbox::new(Some(queue));
    let world = admitted(vec![Capability::Talking]);
    let scoped = outbox.for_script(Some(4));
    scoped.send(&world, say()).unwrap();
    assert!(matches!(
        received.try_recv(),
        Ok(ClientCommand::Chat(Stamped {
            stamp: Stamp { session_id: 4, .. },
            command: ChatCommand::InAdmission { .. }
        }))
    ));
    // Even while the facade exists, the shared native outbox is unscoped.
    outbox.send(&world, say()).unwrap();
    assert!(matches!(
        received.try_recv(),
        Ok(ClientCommand::SendChat(_))
    ));
    assert_eq!(
        outbox.for_script(Some(3)).send(&world, say()),
        Err(Refusal::Away)
    );
    assert!(received.try_recv().is_err());
    drop(scoped);
    outbox.send(&world, say()).unwrap();
    assert!(matches!(
        received.try_recv(),
        Ok(ClientCommand::SendChat(_))
    ));
}

#[test]
fn a_carried_combine_offer_never_authorizes_station_commands() {
    use eq_client_core::{inventory::InventorySlot, tradeskills::WORLD_CONTAINER};
    let (queue, received) = std::sync::mpsc::sync_channel(4);
    let outbox = Outbox::new(Some(queue));
    let world = admitted(vec![Capability::Tradeskills]);
    let combine = |container| {
        ClientCommand::Container(Stamp::now(4).on(ContainerCommand::Combine { container }))
    };
    outbox.send(&world, combine(InventorySlot(23))).unwrap();
    for command in [
        combine(WORLD_CONTAINER),
        ClientCommand::Container(Stamp::now(4).on(ContainerCommand::Open { drop_id: 71 })),
        ClientCommand::Container(Stamp::now(4).on(ContainerCommand::Close { drop_id: 5 })),
    ] {
        assert_eq!(
            outbox.send(&world, command),
            Err(Refusal::Unavailable(Capability::WorldContainers))
        );
    }
    assert!(matches!(
        received.try_recv().unwrap(),
        ClientCommand::Container(Stamped {
            command: ContainerCommand::Combine {
                container: InventorySlot(23),
                ..
            },
            ..
        })
    ));
    assert!(received.try_recv().is_err());
    assert!(world.container().is_none());
    assert!(world.combining().is_none());
}

#[test]
fn unavailable_spell_data_refuses_casting_while_chat_keeps_working() {
    let (queue, received) = std::sync::mpsc::sync_channel(2);
    let outbox = Outbox::new(Some(queue));
    let world = admitted(vec![Capability::Casting, Capability::Talking]);
    let cast = || {
        ClientCommand::Casting(Stamp::now(4).on(CastCommand::Spell {
            request_id: 1,
            gem: 0,
            spell_id: 1,
            target_id: 7,
        }))
    };
    outbox.set_spell_ready(false);
    assert_eq!(outbox.send(&world, cast()), Err(Refusal::SpellData));
    outbox.send(&world, say()).unwrap();
    assert!(matches!(
        received.try_recv(),
        Ok(ClientCommand::SendChat(_))
    ));
    assert!(received.try_recv().is_err());
    // Dropping an existing invisibility state needs no local spell cost,
    // timing or projection, even though it shares the Casting capability.
    outbox
        .send(
            &world,
            ClientCommand::Buff(
                Stamp::now(4).on(BuffCommand::DropInvisibility { steps: Vec::new() }),
            ),
        )
        .unwrap();
    assert!(matches!(received.try_recv(), Ok(ClientCommand::Buff(_))));
    outbox.set_spell_ready(true);
    outbox.send(&world, cast()).unwrap();
    assert!(matches!(
        received.try_recv(),
        Ok(ClientCommand::Casting(Stamped {
            command: CastCommand::Spell { .. },
            ..
        }))
    ));
}

#[test]
fn unavailable_spell_data_preserves_existing_refusal_priority() {
    let (queue, _received) = std::sync::mpsc::sync_channel(1);
    let outbox = Outbox::new(Some(queue));
    outbox.set_spell_ready(false);
    let cast = || {
        ClientCommand::Casting(Stamp::now(4).on(CastCommand::Spell {
            request_id: 1,
            gem: 0,
            spell_id: 1,
            target_id: 7,
        }))
    };
    assert_eq!(
        outbox.send(&ClientWorld::default(), cast()),
        Err(Refusal::NotAdmitted)
    );
    let mut zoning = admitted(vec![Capability::Casting]);
    zoning.apply(
        &WorldUpdate::Connection(eq_client_core::world::Link::Zoning),
        Instant::now(),
        &NoSpells,
    );
    assert_eq!(outbox.send(&zoning, cast()), Err(Refusal::Away));
    assert_eq!(
        outbox.send(&admitted(Vec::new()), cast()),
        Err(Refusal::Unavailable(Capability::Casting))
    );
}

#[test]
fn commands_leave_only_for_what_the_session_offers() {
    let (queue, received) = std::sync::mpsc::sync_channel(1);
    let outbox = Outbox::new(Some(queue));
    let world = admitted(vec![Capability::Talking]);
    let jump = |stamp: Stamp| {
        ClientCommand::Posture(stamp.on(PostureCommand::Jump {
            posture: eq_client_core::JumpPosture::Keep,
        }))
    };
    assert_eq!(
        outbox.post(&world, jump),
        Err(Refusal::Unavailable(Capability::Jumping))
    );
    assert_eq!(outbox.send(&world, say()), Ok(()));
    assert_eq!(received.try_recv().ok(), Some(say()));
    // A full queue refuses rather than waits.
    outbox.send(&world, say()).unwrap();
    assert_eq!(outbox.send(&world, say()), Err(Refusal::Busy));
    drop(received);
    assert_eq!(outbox.send(&world, say()), Err(Refusal::Ended));
    assert_eq!(
        outbox.take_refused(),
        [
            Refusal::Unavailable(Capability::Jumping),
            Refusal::Busy,
            Refusal::Ended
        ]
    );
}

#[test]
fn a_stamp_needs_a_session_and_an_admission() {
    let world = admitted(Capability::ALL.to_vec());
    assert_eq!(Outbox::new(None).stamp(&world), Err(Refusal::Offline));
    let (queue, _received) = std::sync::mpsc::sync_channel(1);
    let outbox = Outbox::new(Some(queue));
    assert_eq!(
        outbox.stamp(&ClientWorld::default()),
        Err(Refusal::NotAdmitted)
    );
    // Between zones, nothing that needs the zone leaves.
    let mut zoning = admitted(Capability::ALL.to_vec());
    zoning.apply(
        &WorldUpdate::Connection(eq_client_core::world::Link::Zoning),
        Instant::now(),
        &NoSpells,
    );
    assert_eq!(outbox.send(&zoning, say()), Err(Refusal::Away));
    assert_eq!(outbox.stamp(&world).map(|stamp| stamp.session_id), Ok(4));
    // The world server's commands need no admission.
    let choose = ClientCommand::SelectCharacter {
        selection_id: 1,
        slot: 0,
        player_trade: eq_client_core::exchange::PlayerTrade::Everyone,
    };
    assert_eq!(outbox.send(&ClientWorld::default(), choose), Ok(()));
}

#[test]
fn a_control_greys_out_while_the_session_lacks_what_it_needs() {
    let mut app = crate::testing::app();
    app.add_systems(Update, (veil, grey_out).chain());
    let control = app
        .world_mut()
        .spawn((Node::default(), Needs::Capability(Capability::Casting)))
        .id();
    let veil_display = |app: &mut App| {
        let children = app.world().get::<Children>(control).unwrap().to_vec();
        app.world().get::<Node>(children[0]).unwrap().display
    };
    // Before any admission nothing is greyed out.
    app.update();
    app.update();
    assert_eq!(veil_display(&mut app), Display::None);
    crate::online::testing::set_world(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        admitted(vec![Capability::Talking]),
    );
    app.update();
    assert_eq!(veil_display(&mut app), Display::Flex);
    crate::online::testing::set_world(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        admitted(Capability::ALL.to_vec()),
    );
    app.update();
    assert_eq!(veil_display(&mut app), Display::None);
}

#[test]
fn an_ability_the_server_does_not_list_is_veiled_like_any_other_need() {
    use eq_client_core::{WorldEvent, WorldUpdate, abilities::Ability};
    let mut world = admitted(Capability::ALL.to_vec());
    assert!(Needs::Ability(Ability::Fishing).offered(&world));
    world.apply(
        &WorldUpdate::Game(WorldEvent::AbilitiesOffered(vec![Ability::Kick])),
        Instant::now(),
        &eq_client_core::world::NoSpells,
    );
    assert!(Needs::Ability(Ability::Kick).offered(&world));
    assert!(!Needs::Ability(Ability::Fishing).offered(&world));
    // An ability also needs the abilities capability.
    let without = admitted(vec![Capability::Talking]);
    assert!(!Needs::Ability(Ability::Kick).offered(&without));
}

#[test]
fn a_control_the_client_lacks_keeps_the_skins_look_and_its_own_reason() {
    let mut app = crate::testing::app();
    app.add_systems(Update, (veil, grey_out).chain());
    let control = app
        .world_mut()
        .spawn((Node::default(), Needs::Missing))
        .id();
    app.update();
    app.update();
    // The skin draws it disabled, so it wears no veil.
    assert!(app.world().get::<Children>(control).is_none());
    // No session offers it, nor the preview offline.
    assert!(!Needs::Missing.offered(&ClientWorld::default()));
    assert!(!Needs::Missing.offered(&admitted(Capability::ALL.to_vec())));
    assert_eq!(Needs::Missing.reason(), MISSING);
    assert_eq!(Needs::Capability(Capability::Casting).reason(), UNAVAILABLE);
}

#[test]
fn what_the_session_leaves_to_the_player_waits_for_their_setting() {
    use eq_client_core::{options::Toggle, qol::Fix};
    let mut world = admitted_with(vec![Capability::Talking], vec![Capability::Map]);
    // The transport's optional capabilities still need a choice. The
    // local map UI no longer needs or requests that capability.
    let map = Needs::Capability(Capability::Map);
    assert!(!map.offered(&world));
    assert_eq!(Needs::of(Toggle::Qol(Fix::MapEverywhere)), None);
    world.choose(vec![Capability::Map]);
    assert!(map.offered(&world));
    assert!(map.offered(&admitted(vec![Capability::Map])));
    // The saved food preference needs the session's meal capability.
    assert_eq!(
        Needs::of(Toggle::Qol(Fix::SkipModifiedFood)),
        Some(Needs::Capability(Capability::Meals))
    );
    assert_eq!(Needs::of(Toggle::Qol(Fix::HiddenWindows)), None);
}

/// The lines of this crate's source that take the outbox as a read-only
/// system parameter, which hides its writes from Bevy (see [`Outbox`]).
fn read_only_outbox_parameters(text: &str) -> Vec<(usize, String)> {
    let closing = "Outbox>";
    let reader = ["Res", "<"].concat();
    text.lines()
        .enumerate()
        .filter(|(_, line)| {
            let code = line.split("//").next().unwrap_or_default();
            code.match_indices(closing).any(|(at, _)| {
                // The path and the lifetime a parameter may spell before it.
                let before = code[..at]
                    .trim_end_matches(|c: char| c.is_alphanumeric() || c == '_' || c == ':')
                    .trim_end_matches("'w, ");
                before.ends_with(&reader)
            })
        })
        .map(|(index, line)| (index + 1, line.trim().to_owned()))
        .collect()
}

#[test]
fn every_system_takes_the_outbox_as_a_writer() {
    fn sources(directory: &std::path::Path, into: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(directory).unwrap().map(Result::unwrap) {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, into);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                into.push(path);
            }
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&root, &mut files);
    assert!(files.len() > 100, "found only {} source files", files.len());
    let mut reports = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        for (line, code) in read_only_outbox_parameters(&text) {
            let file = file.strip_prefix(&root).unwrap().display();
            reports.push(format!("{file}:{line}: {code}"));
        }
    }
    assert!(
        reports.is_empty(),
        "these systems hide the outbox's writes from Bevy; take it as `ResMut`:\n{}",
        reports.join("\n")
    );
}

#[test]
fn the_outbox_rule_catches_each_way_a_system_spells_it() {
    let reader = ["Res", "<"].concat();
    for spelled in [
        "outbox: {}Outbox>,",
        "outbox: {}crate::outbox::Outbox>,",
        "    {}'w, super::outbox::Outbox>,",
        "outbox: Option<{}Outbox>>,",
        "(online, outbox): (ResMut<OnlineState>, {}Outbox>),",
    ] {
        let line = spelled.replace("{}", &reader);
        assert_eq!(read_only_outbox_parameters(&line).len(), 1, "{line}");
    }
    for passed in [
        "outbox: ResMut<Outbox>,",
        "outbox: Option<ResMut<'w, crate::outbox::Outbox>>,",
        "let outbox = world.resource::<Outbox>();",
        "// outbox: {}Outbox>,",
    ] {
        let line = passed.replace("{}", &reader);
        assert_eq!(read_only_outbox_parameters(&line), [], "{line}");
    }
}

#[test]
fn only_casting_discipline_paths_acquire_an_exact_key_after_enqueue() {
    for (dialect, held) in [
        (eq_client_core::GameDialect::Titanium, true),
        (eq_client_core::GameDialect::EqMac, false),
    ] {
        let mut world = admitted(vec![Capability::UsingDisciplines]);
        world.carry_as(dialect);
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let outbox = Outbox::new(Some(tx));
        let request_id = world.reserve_cast_producer_id().unwrap();
        assert!(!world.casting().holds_actions());
        outbox
            .send(
                &world,
                ClientCommand::Casting(Stamp::now(4).on(CastCommand::Discipline {
                    request_id,
                    spell_id: 4503,
                    timer: 1,
                    target_id: 0,
                    timed_self: false,
                })),
            )
            .unwrap();
        assert!(matches!(rx.try_recv(), Ok(ClientCommand::Casting(Stamped {
            command: CastCommand::Discipline { request_id: sent, .. }, .. })) if sent == request_id));
        assert_eq!(world.casting().holds_actions(), held);
        world.apply(
            &WorldUpdate::Game(WorldEvent::CastAnswer(eq_client_core::stamp::Admitted {
                session_id: 4,
                event: eq_client_core::CastAnswer::ProducerSettled {
                    producer: eq_client_core::CastProducerKey::Discipline { request_id },
                    outcome: if held {
                        eq_client_core::CastProducerOutcome::Refused {
                            reason: "controlled pre-submission refusal".into(),
                        }
                    } else {
                        eq_client_core::CastProducerOutcome::NoCastWait
                    },
                },
            })),
            Instant::now(),
            &NoSpells,
        );
        assert!(!world.casting().holds_actions());
    }
}

#[test]
fn every_spell_sent_while_singing_waits_for_its_own_disposition() {
    use eq_client_core::{CastAnswer, CastProducerKey, CastProducerOutcome, stamp::Admitted};
    let mut world = admitted(vec![Capability::Casting, Capability::StoppingSongs]);
    let answer = |event| {
        WorldUpdate::Game(WorldEvent::CastAnswer(Admitted {
            session_id: 4,
            event,
        }))
    };
    world.apply(
        &answer(CastAnswer::Singing { spell_id: Some(73) }),
        Instant::now(),
        &NoSpells,
    );
    assert!(world.casting().gem_stops_song());
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let outbox = Outbox::new(Some(tx));
    for after_stop in [false, true] {
        let request_id = world.reserve_cast_producer_id().unwrap();
        if after_stop {
            outbox
                .post(&world, |stamp| {
                    ClientCommand::Casting(stamp.on(CastCommand::StopSong))
                })
                .unwrap();
            assert!(matches!(
                rx.try_recv(),
                Ok(ClientCommand::Casting(Stamped {
                    command: CastCommand::StopSong,
                    ..
                }))
            ));
            assert!(!world.casting().holds_courtesy());
        }
        outbox
            .post(&world, |stamp| {
                ClientCommand::Casting(stamp.on(CastCommand::Spell {
                    request_id,
                    gem: 1,
                    spell_id: 74,
                    target_id: 7,
                }))
            })
            .unwrap();
        assert!(matches!(rx.try_recv(), Ok(ClientCommand::Casting(Stamped {
            command: CastCommand::Spell { request_id: sent, .. }, .. })) if sent == request_id));
        assert!(world.casting().holds_courtesy());
        let event = if after_stop {
            CastAnswer::Rejected {
                spell_id: 74,
                reason: "controlled refusal".into(),
                string_id: None,
            }
        } else {
            CastAnswer::Singing { spell_id: None }
        };
        world.apply(&answer(event), Instant::now(), &NoSpells);
        assert!(world.casting().holds_courtesy());
        world.apply(
            &answer(CastAnswer::ProducerSettled {
                producer: CastProducerKey::Gem { request_id },
                outcome: if after_stop {
                    CastProducerOutcome::Refused {
                        reason: "controlled refusal".into(),
                    }
                } else {
                    CastProducerOutcome::NoCastWait
                },
            }),
            Instant::now(),
            &NoSpells,
        );
        assert!(!world.casting().holds_courtesy());
        if !after_stop {
            world.apply(
                &answer(CastAnswer::Singing { spell_id: Some(73) }),
                Instant::now(),
                &NoSpells,
            );
            assert!(world.casting().gem_stops_song());
        }
    }
}
