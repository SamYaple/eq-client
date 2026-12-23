use super::{frame_at, pointing, set_focus};
use crate::controls_base::Button;
use crate::{
    chat::{ChatState, system_line},
    items::ItemState,
    online::{OnlineState, testing as session},
    outbox::Outbox,
    script::{Phase, Program, RunStatus, Script},
    windows::{Shown, WindowId},
};
use bevy::{prelude::*, window::PrimaryWindow};
use eq_client_assets::ui::InstalledClient;
use eq_client_core::CastCommand;
use eq_client_core::abilities::SkillCommand;
use eq_client_core::chat::ChatCommand;
use eq_client_core::items::ItemCommand;
use eq_client_core::merchant::MerchantCommand;
use eq_client_core::{ClientCommand, ItemLink, SpawnKind, WorldEvent, chat::Source};
use eq_client_core::{guild::GuildCommand, stamp::Stamp};
use eq_client_core::{loot::LootCommand, stamp::Stamped};
use eq_client_state::asks::Asks;
use std::{path::Path, sync::mpsc};

const ADMISSION: u64 = 9;
const TARGET: u16 = 42;

#[test]
fn bazaar_script_slash_is_the_same_open_only_route_as_typed_input() {
    let titanium = |online: &mut OnlineState| {
        session::generation(online, eq_client_core::GameDialect::Titanium);
    };
    for line in ["bazaar", "BAZAAR ignored words"] {
        let (app, sent) = slash_step(line, |app| {
            titanium(&mut app.world_mut().resource_mut::<OnlineState>());
        });
        assert_eq!(sent, []);
        assert!(crate::chat::commands::testing::waiting::<crate::bazaar::Open>(&app).is_some());
        assert_eq!(
            app.world().resource::<RunStatus>().phase(),
            Phase::Completed
        );
        let mut asks = Asks::default();
        let mut online = OnlineState::new(true);
        titanium(&mut online);
        crate::chat::commands::testing::typed(
            &format!("/{line}"),
            (&mut ChatState::default(), &mut asks),
            &mut online,
            &Outbox::new(None),
            &eq_client_core::qol::Settings::default(),
        )
        .unwrap();
        assert!(asks.waiting::<crate::bazaar::Open>().is_some());
    }
    let mut asks = Asks::default();
    let mut unsupported = OnlineState::new(true);
    session::generation(&mut unsupported, eq_client_core::GameDialect::EqMac);
    let _ = crate::chat::commands::testing::typed(
        "/bazaar",
        (&mut ChatState::default(), &mut asks),
        &mut unsupported,
        &Outbox::new(None),
        &eq_client_core::qol::Settings::default(),
    );
    assert_eq!(asks.waiting::<crate::bazaar::Open>(), None);
}

#[test]
fn normal_script_slash_cast_and_loot_share_the_ordinary_action_paths() {
    for casting in [true, false] {
        let (mut app, rx) = app();
        app.add_systems(Update, crate::cast_loot::run.after(super::super::drive));
        let mut player = session::player(7);
        player.memorized_spells[7] = Some(14);
        player.spell_refresh_ms = Some([0; 8]);
        session::admit(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            ADMISSION,
            player,
        );
        let source = if casting {
            "slash(\"cast 8\")"
        } else {
            select_service(&mut app, SpawnKind::NpcCorpse, 1, 10.0);
            "slash(\"loot all\")"
        };
        start(&mut app, source);
        for ms in (0..=500).step_by(16) {
            frame_at(&mut app, ms);
        }
        assert_eq!(
            app.world().resource::<RunStatus>().phase(),
            Phase::Completed
        );
        let command = rx.try_recv().unwrap();
        if casting {
            assert!(matches!(
                command,
                ClientCommand::Casting(Stamped {
                    stamp: Stamp {
                        session_id: ADMISSION,
                        ..
                    },
                    command: CastCommand::Spell {
                        gem: 7,
                        spell_id: 14,
                        target_id: 0,
                        ..
                    }
                })
            ));
        } else {
            assert!(matches!(
                command,
                ClientCommand::Looting(Stamped {
                    stamp: Stamp {
                        session_id: ADMISSION,
                        ..
                    },
                    command: LootCommand::Open {
                        corpse_id: TARGET,
                        ..
                    }
                })
            ));
        }
        assert!(rx.try_recv().is_err());
    }
}

fn app() -> (App, mpsc::Receiver<ClientCommand>) {
    let mut app = pointing(Vec::new());
    let window = app
        .world_mut()
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(app.world())
        .unwrap();
    set_focus(&mut app, window, true);
    let mut online = OnlineState::new(true);
    session::admit(&mut online, ADMISSION, session::player(7));
    let (tx, rx) = mpsc::sync_channel(4);
    app.insert_resource(online)
        .insert_resource(Outbox::new(Some(tx)))
        .world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .installed_client = InstalledClient::EqMac;
    (app, rx)
}

fn start(app: &mut App, source: &str) {
    let program = Program::parse(source, Path::new(".")).unwrap();
    app.insert_resource(Script::from_program(program));
}

#[test]
fn scripted_inspect_note_uses_only_the_current_own_inspection_editor() {
    use eq_client_core::inspection::{Inspection, PlayerInspection};
    let (mut app, _) = app();
    let name = app
        .world()
        .resource::<OnlineState>()
        .world()
        .player()
        .unwrap()
        .name
        .clone();
    session::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::PlayerInspection(PlayerInspection {
            session_id: ADMISSION,
            name,
            report: Inspection {
                recipient_id: 7,
                player_id: 7,
                equipment: Vec::new(),
                text: "Before".into(),
            },
        })],
    );
    app.world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::PlayerInspection);
    let id = app
        .world_mut()
        .spawn((
            crate::dialogs::note::Field(ADMISSION),
            bevy::text::EditableText::new("Before"),
        ))
        .id();
    start(&mut app, &format!("inspect_note({ADMISSION}, \"After\")"));
    for ms in (0..=160).step_by(16) {
        frame_at(&mut app, ms);
    }
    assert_eq!(
        app.world().resource::<RunStatus>().phase(),
        Phase::Completed
    );
    let message = |app: &App| {
        app.world()
            .get::<bevy::text::EditableText>(id)
            .unwrap()
            .value()
            .to_string()
    };
    assert_eq!(message(&app), "After");
    start(
        &mut app,
        &format!("inspect_note({}, \"Stale\")", ADMISSION + 1),
    );
    for ms in (176..=336).step_by(16) {
        frame_at(&mut app, ms);
    }
    assert_eq!(app.world().resource::<RunStatus>().phase(), Phase::Failed);
    assert_eq!(message(&app), "After");
}

fn select_service(app: &mut App, kind: SpawnKind, class: u8, distance: f32) -> String {
    let mut online = app.world_mut().resource_mut::<OnlineState>();
    let mut spawn = session::pet(TARGET, 7);
    spawn.kind = kind;
    spawn.class = Some(class);
    spawn.pet_owner = None;
    spawn.position.x = distance;
    session::spawn_entry(&mut online, TARGET, spawn);
    online.select_target(Some(TARGET));
    let revision = online.world().spawn(TARGET).unwrap().revision;
    format!("interact({ADMISSION}, {TARGET}, {revision})")
}

fn refused(app: &App, line: usize, reason: &str) {
    let status = app.world().resource::<RunStatus>();
    assert_eq!(status.phase(), Phase::Failed);
    assert_eq!(status.line(), Some(line));
    assert_eq!(status.events().back().unwrap().message, reason);
}

#[test]
fn scripted_interaction_opens_only_the_exact_selected_service() {
    for (kind, class) in [
        (SpawnKind::Npc, 41),
        (SpawnKind::Npc, 40),
        (SpawnKind::NpcCorpse, 1),
    ] {
        let (mut app, rx) = app();
        let source = select_service(&mut app, kind, class, 10.0);
        start(&mut app, &source);
        frame_at(&mut app, 0);
        frame_at(&mut app, 10);
        let world = app.world();
        let online = world.resource::<OnlineState>();
        assert_eq!(world.resource::<RunStatus>().phase(), Phase::Completed);
        assert_eq!(online.world().target().selected, Some(TARGET));
        match class {
            41 => {
                assert!(matches!(
                    rx.try_recv(),
                    Ok(ClientCommand::Merchant(Stamped {
                        stamp: Stamp {
                            session_id: ADMISSION,
                            ..
                        },
                        command: MerchantCommand::Shop {
                            merchant_id: TARGET,
                            open: true,
                            ..
                        }
                    }))
                ));
                assert!(online.world().merchant().is_none());
                assert_eq!(online.world().opening_shop(), Some(TARGET));
            }
            40 => assert!(world.resource::<Shown>().is_open(WindowId::Bank)),
            _ => {
                assert!(matches!(
                    rx.try_recv(),
                    Ok(ClientCommand::Looting(Stamped {
                        stamp: Stamp {
                            session_id: ADMISSION,
                            ..
                        },
                        command: LootCommand::Open {
                            corpse_id: TARGET,
                            ..
                        }
                    }))
                ));
                let loot = online.world().loot().unwrap();
                assert_eq!(loot.corpse_id, TARGET);
                assert!(!loot.listed);
            }
        }
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn scripted_interaction_refuses_reselection_range_and_pending_open() {
    for (case, reason) in [
        (
            "retarget",
            "Interaction target changed or is no longer available",
        ),
        (
            "replaced",
            "Interaction target changed or is no longer available",
        ),
        ("range", "Interaction target is out of reach"),
        (
            "pending",
            "Close or settle the current transaction before opening another",
        ),
    ] {
        let (mut app, rx) = app();
        let distance = if case == "range" { 21.0 } else { 10.0 };
        let source = select_service(&mut app, SpawnKind::Npc, 41, distance);
        match case {
            "retarget" => app
                .world_mut()
                .resource_mut::<OnlineState>()
                .select_target(None),
            "replaced" => {
                let replacement = select_service(&mut app, SpawnKind::Npc, 41, distance);
                assert_ne!(source, replacement);
            }
            _ => (),
        }
        let source = if case == "pending" {
            format!("{source}\n{source}\nreport(\"must not run\")")
        } else {
            format!("{source}\nreport(\"must not run\")")
        };
        start(&mut app, &source);
        frame_at(&mut app, 0);
        frame_at(&mut app, 10);
        frame_at(&mut app, 20);
        let line = if case == "pending" {
            assert!(matches!(
                rx.try_recv(),
                Ok(ClientCommand::Merchant(Stamped {
                    command: MerchantCommand::Shop {
                        merchant_id: TARGET,
                        ..
                    },
                    ..
                }))
            ));
            2
        } else {
            1
        };
        refused(&app, line, reason);
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn scripted_interaction_refuses_training_pending_container_and_combine() {
    use eq_client_core::{
        inventory::InventorySlot,
        tradeskills::CombineUpdate,
        training::{TrainingOffer, TrainingUpdate},
    };

    let conflicts: [fn(&mut OnlineState); 3] = [
        |online| {
            session::news(
                online,
                [WorldEvent::Training(TrainingUpdate::Offered(
                    TrainingOffer {
                        trainer: 75,
                        caps: vec![0; 100],
                        language_caps: Vec::new(),
                        price_scale: None,
                    },
                ))],
            );
            assert_eq!(online.world().training().unwrap().trainer, 75);
        },
        |online| {
            online.ask_container(90);
            assert_eq!(online.world().pending_container_open(), Some(90));
            assert!(online.world().container().is_none());
        },
        |online| {
            let slot = InventorySlot(22);
            session::news(online, [WorldEvent::Combine(CombineUpdate::Started(slot))]);
            assert_eq!(online.world().combining(), Some(slot));
        },
    ];
    for setup in conflicts {
        for (kind, class) in [
            (SpawnKind::Npc, 41),
            (SpawnKind::Npc, 40),
            (SpawnKind::NpcCorpse, 1),
        ] {
            let (mut app, rx) = app();
            let source = select_service(&mut app, kind, class, 10.0);
            setup(&mut app.world_mut().resource_mut::<OnlineState>());
            start(&mut app, &format!("{source}\nreport(\"must not run\")"));
            frame_at(&mut app, 0);
            frame_at(&mut app, 10);
            refused(
                &app,
                1,
                "Close or settle the current transaction before opening another",
            );
            let world = app.world();
            let online = world.resource::<OnlineState>();
            assert!(!world.resource::<Shown>().is_open(WindowId::Bank));
            assert!(online.world().loot().is_none());
            assert!(online.world().opening_shop().is_none());
            assert!(rx.try_recv().is_err());
        }
    }
}

fn linked_message(app: &mut App) -> (u64, String) {
    let body = format!("00002A{}1234ABCD", "0".repeat(31));
    let mut line = system_line("Synthetic blade");
    line.source = Source::Server;
    line.message.item_links.push(ItemLink {
        body: body.clone(),
        text: "Synthetic blade".into(),
        item_id: 42,
        start: 0,
        end: 0,
        text_start: 0,
        text_end: 15,
    });
    app.world_mut()
        .resource_scope(|world, mut chat: Mut<ChatState>| {
            chat.receive(line, world.resource::<OnlineState>());
            (chat.history.revision(), body)
        })
}

#[test]
fn scripted_item_inspection_reuses_the_exact_received_link_and_definition() {
    let (mut app, rx) = app();
    let (message, body) = linked_message(&mut app);
    app.add_systems(Update, crate::items::input.after(crate::script::drive));
    let source = format!("inspect_link({ADMISSION}, {message}, 0)");
    start(&mut app, &source);
    frame_at(&mut app, 0);
    let ClientCommand::Item(Stamped { stamp, command }) = rx.try_recv().unwrap() else {
        panic!("expected the link's inspection");
    };
    assert_eq!(
        (stamp.session_id, command),
        (ADMISSION, ItemCommand::InspectLink { link_body: body })
    );
    assert_eq!(
        app.world().resource::<ItemState>().inspection(),
        Some((42, false))
    );
    let mut definition = crate::preview::items().remove(0).details;
    definition.id = 42;
    session::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::ItemDetails(Box::new(definition))],
    );
    frame_at(&mut app, 10);
    assert_eq!(
        app.world().resource::<RunStatus>().phase(),
        Phase::Completed
    );
    assert_eq!(
        app.world().resource::<ItemState>().inspection(),
        Some((42, true))
    );
    assert!(rx.try_recv().is_err());
}

#[test]
fn scripted_item_inspection_refuses_unknown_and_stale_links() {
    for case in ["ordinal", "admission", "evicted"] {
        let (mut app, rx) = app();
        let (message, _) = linked_message(&mut app);
        let mut admission = ADMISSION;
        let mut ordinal = 0;
        match case {
            "ordinal" => ordinal = 1,
            "admission" => admission += 1,
            _ => {
                for _ in 0..16 {
                    linked_message(&mut app);
                }
                let chat = app.world().resource::<ChatState>();
                assert!(chat.history.line(message).is_some());
            }
        }
        start(
            &mut app,
            &format!("inspect_link({admission}, {message}, {ordinal})"),
        );
        frame_at(&mut app, 0);
        frame_at(&mut app, 10);
        let reason = if case == "admission" {
            "Item inspection needs the current admission"
        } else {
            "Item link is unknown or no longer available"
        };
        refused(&app, 1, reason);
        assert!(app.world().resource::<ItemState>().inspection().is_none());
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn a_named_social_script_control_runs_on_any_session() {
    for local in [false, true] {
        let (mut app, rx) = app();
        let program = Program::parse("social(\"play Test\")", Path::new(".")).unwrap();
        app.insert_resource(Script::from_program(program).local_session(local));
        frame_at(&mut app, 0);
        frame_at(&mut app, 10);
        assert!(matches!(
            crate::chat::commands::testing::waiting(&app),
            Some(crate::socials::Queued { request: crate::socials::Request::Play(name), owner: Some(_) }) if name == "Test"
        ));
        assert_eq!(
            app.world().resource::<RunStatus>().phase(),
            Phase::Completed
        );
        assert!(rx.try_recv().is_err());
    }
}

fn socials_app() -> (App, mpsc::Receiver<ClientCommand>) {
    let (mut app, rx) = app();
    install_socials(&mut app);
    frame_at(&mut app, 0);
    (app, rx)
}

pub(super) fn install_socials(app: &mut App) {
    session::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::WorldName {
            short_name: "LocalFixture".into(),
        }],
    );
    app.init_resource::<crate::script::AuthoredInput>()
        .init_resource::<crate::script::RunControl>()
        .add_systems(
            Update,
            (
                crate::profile_files::follow,
                crate::socials::prepare,
                crate::socials::update,
            )
                .chain()
                .after(crate::script::drive),
        );
    queue_social(app, "/social set Test | /say First | /say Later");
}

fn queue_social(app: &mut App, text: &str) {
    let request = crate::socials::Request::parse(text).unwrap().unwrap();
    crate::socials::queue(&mut app.world_mut().resource_mut::<Asks>(), request, None).unwrap();
}

fn control_at(app: &mut App, request: crate::script::Request, ms: u64) {
    app.world_mut()
        .resource_mut::<crate::script::RunControl>()
        .request(request);
    frame_at(app, ms);
}

#[test]
fn single_step_applies_social_edits_without_interrupting_a_manual_social() {
    use crate::{
        hud::hotbar::{Action, Bindings},
        script::Request,
        socials::State,
    };

    let (mut app, rx) = socials_app();
    let program = Program::parse(
        "social(\"set Stepped | /say Synthetic\")\nsocial(\"bind 1 Stepped\")\nsocial(\"delete Stepped\")\nwait(1000)",
        Path::new("."),
    ).unwrap();
    app.insert_resource(Script::from_program(program).local_session(true));
    queue_social(&mut app, "/social play Test");
    control_at(&mut app, Request::Pause, 10);
    assert_eq!(
        app.world().resource::<Script>().status().phase(),
        Phase::Paused
    );
    assert_eq!(
        rx.try_recv().unwrap(),
        ClientCommand::SendChat(eq_client_core::OutboundChat::Say("First".into()))
    );

    // The manual social's next line waits one runner step (100 ms).
    control_at(&mut app, Request::Step, 120);
    assert_eq!(
        app.world().resource::<ChatState>().newest(),
        "Saved social Stepped."
    );
    assert_eq!(
        rx.try_recv().unwrap(),
        ClientCommand::SendChat(eq_client_core::OutboundChat::Say("Later".into()))
    );
    frame_at(&mut app, 130);
    assert_eq!(
        app.world().resource::<Script>().status().phase(),
        Phase::Paused
    );

    control_at(&mut app, Request::Step, 140);
    let Some(Action::Social(id)) = app.world().resource::<Bindings>().0[0] else {
        panic!("the single-stepped bind did not run");
    };
    assert_eq!(app.world().resource::<State>().name(id), Some("Stepped"));
    frame_at(&mut app, 150);
    assert_eq!(
        app.world().resource::<Script>().status().phase(),
        Phase::Paused
    );

    control_at(&mut app, Request::Step, 160);
    assert_eq!(app.world().resource::<State>().name(id), None);
    assert!(rx.try_recv().is_err());
}

#[test]
fn single_step_plays_one_social_line_even_if_the_script_resumes_immediately() {
    use crate::script::Request;

    let (mut app, rx) = socials_app();
    let program = Program::parse("social(\"play Test\")\nwait(1000)", Path::new(".")).unwrap();
    app.insert_resource(Script::from_program(program).local_session(true));
    control_at(&mut app, Request::Pause, 10);
    assert_eq!(
        app.world().resource::<Script>().status().phase(),
        Phase::Paused
    );
    assert!(rx.try_recv().is_err());

    control_at(&mut app, Request::Step, 20);
    assert_eq!(
        rx.try_recv().unwrap(),
        ClientCommand::SendChat(eq_client_core::OutboundChat::Say("First".into()))
    );

    control_at(&mut app, Request::Resume, 30);
    frame_at(&mut app, 40);
    assert!(rx.try_recv().is_err());
}

#[test]
fn stopping_or_pausing_a_script_retires_its_social_before_the_next_line() {
    use crate::script::{Request, RunControl};

    for control in [Request::Stop, Request::Pause] {
        let (mut app, rx) = socials_app();
        let program = Program::parse("social(\"play Test\")\nwait(1000)", Path::new(".")).unwrap();
        app.insert_resource(Script::from_program(program).local_session(true));
        frame_at(&mut app, 10);
        assert_eq!(
            rx.try_recv().unwrap(),
            ClientCommand::SendChat(eq_client_core::OutboundChat::Say("First".into()))
        );
        app.world_mut()
            .resource_mut::<RunControl>()
            .request(control);
        frame_at(&mut app, 20);
        frame_at(&mut app, 30);
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn native_takeover_cancels_a_background_scripts_social() {
    let (mut app, window) = super::background(Vec::new());
    let mut online = OnlineState::new(true);
    session::admit(&mut online, ADMISSION, session::player(7));
    let (tx, rx) = mpsc::sync_channel(4);
    app.insert_resource(online)
        .insert_resource(Outbox::new(Some(tx)));
    install_socials(&mut app);
    frame_at(&mut app, 0);
    let program = Program::parse("social(\"play Test\")\nwait(1000)", Path::new(".")).unwrap();
    app.insert_resource(Script::from_program(program).local_session(true));
    frame_at(&mut app, 10);
    assert_eq!(
        rx.try_recv().unwrap(),
        ClientCommand::SendChat(eq_client_core::OutboundChat::Say("First".into()))
    );
    super::native_key(&mut app, window, KeyCode::KeyW, true);
    frame_at(&mut app, 20);
    super::native_key(&mut app, window, KeyCode::KeyW, false);
    frame_at(&mut app, 30);
    assert!(rx.try_recv().is_err());
}

#[test]
fn a_refused_social_definition_never_queues_its_lines() {
    let (mut app, rx) = socials_app();
    let _ = select_service(&mut app, SpawnKind::Npc, 41, 10.0);
    let result = crate::chat::commands::testing::request_in(
        &mut app,
        "/social set Unsafe | /exit | /ranged",
    )
    .unwrap();
    assert!(result.is_err());
    frame_at(&mut app, 10);
    frame_at(&mut app, 20);
    assert!(rx.try_recv().is_err());
    assert_eq!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .target()
            .selected,
        Some(TARGET)
    );
}

#[test]
fn a_stopped_script_does_not_cancel_a_manually_owned_social() {
    use crate::script::{Request, RunControl};

    let (mut app, rx) = socials_app();
    let program = Program::parse("wait(1000)", Path::new(".")).unwrap();
    app.insert_resource(Script::from_program(program));
    queue_social(&mut app, "/social play Test");
    frame_at(&mut app, 10);
    assert_eq!(
        rx.try_recv().unwrap(),
        ClientCommand::SendChat(eq_client_core::OutboundChat::Say("First".into()))
    );
    app.world_mut()
        .resource_mut::<RunControl>()
        .request(Request::Stop);
    // The next line waits one runner step (100 ms).
    frame_at(&mut app, 120);
    assert_eq!(
        rx.try_recv().unwrap(),
        ClientCommand::SendChat(eq_client_core::OutboundChat::Say("Later".into()))
    );
    assert!(rx.try_recv().is_err());
}

#[test]
fn a_public_script_press_cannot_activate_a_social_but_a_native_press_can() {
    let (mut app, rx) = socials_app();
    queue_social(&mut app, "/social bind 1 Test");
    frame_at(&mut app, 10);
    start(&mut app, "press(1)");
    frame_at(&mut app, 20);
    assert!(rx.try_recv().is_err());
    assert!(
        app.world()
            .resource::<ChatState>()
            .newest()
            .contains("named social step")
    );
    frame_at(&mut app, 30);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Digit1);
    frame_at(&mut app, 40);
    assert_eq!(
        rx.try_recv().unwrap(),
        ClientCommand::SendChat(eq_client_core::OutboundChat::Say("First".into()))
    );
}

#[test]
fn scripted_link_composition_edits_the_draft_and_sends_no_request() {
    let (mut app, rx) = app();
    let (message, _) = linked_message(&mut app);
    start(
        &mut app,
        &format!("compose_link({ADMISSION}, {message}, 0)"),
    );
    frame_at(&mut app, 0);
    frame_at(&mut app, 10);
    assert_eq!(
        app.world().resource::<RunStatus>().phase(),
        Phase::Completed
    );
    assert_eq!(
        app.world().resource::<ChatState>().draft(),
        "Synthetic blade"
    );
    assert!(rx.try_recv().is_err());
}

#[test]
fn scripted_owned_link_uses_the_current_received_item_without_sending() {
    use eq_client_core::{
        GameDialect, ItemDetails,
        inventory::{InventoryItem, InventorySlot, InventoryUpdate, ItemPlacement},
    };

    let (mut app, rx) = app();
    let slot = InventorySlot(23);
    let mut item = InventoryItem {
        slot,
        activation: default(),
        scroll_spell: None,
        book: None,
        rules: ItemPlacement {
            titanium_link_hash: Some(0x1234_abcd),
            ..default()
        },
        details: ItemDetails {
            id: 42,
            name: "Synthetic blade".into(),
            base_held_model: None,
            equipment: None,
            bonuses: None,
            lore: String::new(),
            weight_tenths: 0,
            slots: 0,
            classes: 0,
            races: 0,
            flags: Vec::new(),
            stats: Vec::new(),
            price: None,
            icon: None,
        },
        stack_count: None,
        charges: 0,
        bag_slots: 0,
        augments: Default::default(),
    };
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        session::generation(&mut online, GameDialect::Titanium);
        session::inventory(&mut online, InventoryUpdate::Snapshot(vec![item.clone()]));
    }

    start(&mut app, "compose_owned_link(8, 23)");
    frame_at(&mut app, 0);
    frame_at(&mut app, 10);
    refused(&app, 1, "Item link composition needs the current admission");
    assert_eq!(app.world().resource::<ChatState>().draft(), "");

    let source = format!("compose_owned_link({ADMISSION}, 23)");
    start(&mut app, &source);
    frame_at(&mut app, 20);
    frame_at(&mut app, 30);
    assert_eq!(
        app.world().resource::<RunStatus>().phase(),
        Phase::Completed
    );
    assert_eq!(
        app.world().resource::<ChatState>().draft(),
        "Synthetic blade"
    );

    item.rules.titanium_link_hash = None;
    session::inventory(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        InventoryUpdate::Set(vec![item]),
    );
    start(&mut app, &source);
    frame_at(&mut app, 40);
    frame_at(&mut app, 50);
    refused(
        &app,
        1,
        "This item lacks the metadata needed to make a link",
    );
    assert_eq!(
        app.world().resource::<ChatState>().draft(),
        "Synthetic blade"
    );
    assert!(rx.try_recv().is_err());
}

#[test]
fn scripted_item_inspection_does_not_replace_a_pending_request() {
    let (mut app, rx) = app();
    let (message, _) = linked_message(&mut app);
    let action = format!("inspect_link({ADMISSION}, {message}, 0)");
    start(&mut app, &format!("{action}\n{action}"));
    for ms in [0, 10, 20] {
        frame_at(&mut app, ms);
    }
    refused(&app, 2, "Wait for the current item inspection");
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Item(Stamped {
            command: ItemCommand::InspectLink { .. },
            ..
        }))
    ));
    assert!(rx.try_recv().is_err());
    assert_eq!(
        app.world().resource::<ItemState>().inspection(),
        Some((42, false))
    );
}

#[test]
fn guild_slash_steps_dispatch_typed_guild_commands_without_sending_chat() {
    use bevy::ecs::system::RunSystemOnce;
    use eq_client_core::{
        guild::{GuildMember, GuildTribute, GuildUpdate},
        listing::GuildRank,
    };
    for (source, expected) in [
        (
            "slash(\"guildinvite Member\")",
            GuildCommand::Invite {
                name: "Member".into(),
                officer: false,
            },
        ),
        (
            "slash(\"guildremove Member\")",
            GuildCommand::Remove {
                name: "Member".into(),
            },
        ),
        (
            "slash(\"guildmotd Fixture notice\")",
            GuildCommand::SetMotd {
                motd: "Fixture notice".into(),
            },
        ),
        ("slash(\"getguildmotd\")", GuildCommand::RequestMotd),
    ] {
        let (mut app, rx) = app();
        let mut player = session::player(7);
        player.listing.guild = Some(3);
        player.listing.guild_rank = Some(GuildRank::Leader);
        {
            let mut online = app.world_mut().resource_mut::<OnlineState>();
            session::admit(&mut online, ADMISSION, player);
            let mut member = session::pet(TARGET, 7);
            member.kind = SpawnKind::Player;
            member.name = "Member".into();
            session::spawn_entry(&mut online, TARGET, member);
            session::news(
                &mut online,
                [WorldEvent::Guild(GuildUpdate::Members(vec![GuildMember {
                    name: "Member".into(),
                    level: 5,
                    class: 1,
                    rank: GuildRank::Member,
                    banker: false,
                    alt: false,
                    last_on: 0,
                    tribute: GuildTribute {
                        on: false,
                        total: 0,
                        last: 0,
                    },
                    note: String::new(),
                    zone_id: None,
                }]))],
            );
        }
        start(&mut app, source);
        frame_at(&mut app, 0);
        frame_at(&mut app, 10);
        assert!(
            app.world()
                .resource::<eq_client_state::asks::Asks>()
                .waiting::<crate::guild::Command>()
                .is_some()
        );
        assert!(
            rx.try_recv().is_err(),
            "the slash step must defer to the typed handler"
        );
        app.world_mut()
            .run_system_once(crate::guild::commands)
            .unwrap();
        // A stamp's time is the moment of the step, so the admission and what
        // was asked are compared.
        let ClientCommand::Guild(Stamped { stamp, command }) = rx.try_recv().unwrap() else {
            panic!("expected a guild command: {expected:?}");
        };
        assert_eq!((stamp.session_id, command), (ADMISSION, expected));
        assert!(rx.try_recv().is_err());
    }
}

/// Runs one `slash` step to its end, returning what it sent.
fn slash_step(line: &str, prepare: impl FnOnce(&mut App)) -> (App, Vec<ClientCommand>) {
    let (mut app, rx) = app();
    prepare(&mut app);
    start(&mut app, &format!("slash(\"{line}\")"));
    // A run started for this admission, as the control inbox starts one.
    let zone = app
        .world()
        .resource::<OnlineState>()
        .world()
        .zone()
        .to_owned();
    app.world_mut()
        .resource_mut::<Script>()
        .progress
        .expected_world = Some(crate::script::ExpectedWorld {
        admission_id: ADMISSION,
        zone,
    });
    frame_at(&mut app, 0);
    frame_at(&mut app, 10);
    let sent = rx.try_iter().collect();
    (app, sent)
}

/// The admission and words of each chat command sent. A stamp's time is the
/// moment of sending, so it is left out.
fn words(sent: &[ClientCommand]) -> Vec<(u64, ChatCommand)> {
    sent.iter()
        .map(|command| match command {
            ClientCommand::Chat(Stamped { stamp, command }) => (stamp.session_id, command.clone()),
            other => panic!("expected chat words: {other:?}"),
        })
        .collect()
}

#[test]
fn a_slash_step_runs_its_line_as_typing_would() {
    use eq_client_core::OutboundChat;
    let said = |message| {
        (
            ADMISSION,
            ChatCommand::InAdmission {
                message,
                tongue: eq_client_core::Tongue::COMMON,
            },
        )
    };
    // Chat words go as typed ones do, stamped with the script's admission.
    let (app, sent) = slash_step("say Hail", |_| ());
    assert_eq!(words(&sent), [said(OutboundChat::Say("Hail".into()))]);
    assert_eq!(
        app.world().resource::<RunStatus>().phase(),
        Phase::Completed
    );
    let (_, sent) = slash_step("tell Friend Hello there", |_| ());
    assert_eq!(
        words(&sent),
        [said(OutboundChat::Tell {
            recipient: "Friend".into(),
            message: "Hello there".into(),
        })]
    );
    // /reply answers the latest teller, as typed.
    let (_, sent) = slash_step("reply thanks", |app| {
        app.world_mut()
            .resource_mut::<ChatState>()
            .contacts
            .lists
            .replies
            .heard("Teller");
    });
    assert_eq!(
        words(&sent),
        [said(OutboundChat::Tell {
            recipient: "Teller".into(),
            message: "thanks".into(),
        })]
    );
    // A surname waits for the typed command's question.
    let (app, sent) = slash_step("surname Exemplum", |_| ());
    assert_eq!(sent, []);
    assert_eq!(
        crate::chat::commands::testing::waiting(&app),
        Some(&crate::surname::Wanted("Exemplum".into()))
    );
    // The friends list is the typed command's to change.
    let (app, sent) = slash_step("friend Example", |_| ());
    assert_eq!(sent, []);
    assert_eq!(
        app.world().resource::<ChatState>().contacts.asked,
        Some(crate::contacts::Asked::Friends(Some("Example".into())))
    );
    // An abbreviation resolves before any handler reads it: /raid used to
    // reach the game commands raw and fail, but typed it toggles the window.
    let (app, sent) = slash_step("raid", |_| ());
    assert_eq!(sent, []);
    assert_eq!(
        app.world().resource::<RunStatus>().phase(),
        Phase::Completed
    );
    assert_eq!(
        crate::chat::commands::testing::waiting(&app),
        Some(&crate::windows::Toggled(WindowId::Raid))
    );
    // A word that resolves to nothing is passed over without a line, as
    // typing passes it over.
    let (app, sent) = slash_step("zzzz", |_| ());
    assert_eq!(sent, []);
    assert_eq!(
        app.world().resource::<RunStatus>().phase(),
        Phase::Completed
    );
    // A social still goes to the named step, however it is spelled.
    for line in ["social play Test", "SOCIAL play Test"] {
        let (app, sent) = slash_step(line, |_| ());
        assert_eq!(sent, []);
        refused(&app, 1, "Use a named social step in a script.");
    }
}

#[test]
fn fixed_qol_slash_reports_take_the_typed_route_and_its_pace() {
    // A script may do what a player types: its report runs the typed line,
    // stamped with its admission, and nothing more is sent than typing the
    // same line sends. Legacy false settings cannot redirect its words.
    let qol = eq_client_core::qol::Settings::default();
    let report_options = |app: &mut App| {
        let options = crate::options::OptionsState::new(&eq_client_core::options::Options::read(
            "typed_reports = false\nfree_chase_tilt = false\n",
            eq_client_core::options::Options::default(),
        ));
        app.insert_resource(options);
    };
    for line in [
        "petition I am stuck",
        "bug doors: it will not open",
        "bug pathing:",
        "feedback a note",
    ] {
        let (app, sent) = slash_step(line, report_options);
        assert_eq!(
            app.world().resource::<RunStatus>().phase(),
            Phase::Completed,
            "{line}"
        );
        let (sender, typed_rx) = std::sync::mpsc::sync_channel(4);
        let (mut typed, mut asks) = (ChatState::default(), Asks::default());
        let mut online = OnlineState::new(true);
        session::admit(&mut online, ADMISSION, session::player(7));
        crate::chat::commands::testing::typed(
            &format!("/{line}"),
            (&mut typed, &mut asks),
            &mut online,
            &Outbox::new(Some(sender)),
            &qol,
        )
        .unwrap();
        let typed: Vec<ClientCommand> = typed_rx.try_iter().collect();
        assert_eq!(sent.len(), 1, "{line}: {sent:?}");
        assert_eq!(typed.len(), 1, "{line}: {typed:?}");
        assert_eq!(
            std::mem::discriminant(&sent[0]),
            std::mem::discriminant(&typed[0]),
            "{line}"
        );
        assert!(
            matches!(
                sent[0],
                ClientCommand::Report(Stamped {
                    stamp: Stamp {
                        session_id: ADMISSION,
                        ..
                    },
                    ..
                })
            ),
            "{line}: {sent:?}"
        );
    }
    // Only blank tails open their windows and send nothing.
    for (line, report) in [
        ("bugreport   ", crate::report_windows::Report::Bug),
        ("feedback   ", crate::report_windows::Report::Feedback),
    ] {
        let (app, sent) = slash_step(line, report_options);
        assert_eq!(sent, [], "{line}");
        assert_eq!(
            crate::chat::commands::testing::waiting(&app),
            Some(&crate::report_windows::Open(report)),
            "{line}"
        );
    }
    // Two reports in a row go as a script's steps go, one a frame, each
    // counted against the run's actions like any other line it sends.
    let (mut app, rx) = app();
    start(&mut app, "slash(\"petition one\")\nslash(\"petition two\")");
    let zone = app
        .world()
        .resource::<OnlineState>()
        .world()
        .zone()
        .to_owned();
    app.world_mut()
        .resource_mut::<Script>()
        .progress
        .expected_world = Some(crate::script::ExpectedWorld {
        admission_id: ADMISSION,
        zone,
    });
    frame_at(&mut app, 0);
    assert_eq!(rx.try_iter().count(), 1);
    frame_at(&mut app, 10);
    assert_eq!(rx.try_iter().count(), 1);
}

#[test]
fn normal_script_petition_view_delete_uses_three_ordered_stamped_commands_once() {
    use eq_client_core::reports::ReportCommand;
    let (mut app, rx) = app();
    start(
        &mut app,
        "slash(\"petition Synthetic request.\")\nslash(\"viewpetition\")\nslash(\"deletepetition\")",
    );
    let zone = app
        .world()
        .resource::<OnlineState>()
        .world()
        .zone()
        .to_owned();
    app.world_mut()
        .resource_mut::<Script>()
        .progress
        .expected_world = Some(crate::script::ExpectedWorld {
        admission_id: ADMISSION,
        zone,
    });
    for ms in (0..=500).step_by(16) {
        frame_at(&mut app, ms);
    }
    assert_eq!(
        app.world().resource::<RunStatus>().phase(),
        Phase::Completed
    );
    let commands = rx
        .try_iter()
        .map(|command| {
            let ClientCommand::Report(Stamped { stamp, command }) = command else {
                panic!("expected a normal report command");
            };
            assert_eq!(stamp.session_id, ADMISSION);
            command
        })
        .collect::<Vec<_>>();
    assert_eq!(
        commands,
        [
            ReportCommand::Petition {
                text: "Synthetic request.".into()
            },
            ReportCommand::ViewPetition,
            ReportCommand::DeletePetition
        ]
    );
    assert_eq!(
        crate::chat::commands::testing::waiting::<crate::reports::ReportLine>(&app),
        None
    );
    frame_at(&mut app, 180_000);
    assert_eq!(rx.try_iter().count(), 0);
    assert_eq!(app.world().resource::<ChatState>().report_echo.len(), 1);
}

#[test]
fn normal_script_view_delete_toggle_ticket_mode_and_keep_text_mode_on_the_command_path() {
    for on in [false, true] {
        for initial_open in [false, true] {
            for line in ["viewpetition", "deletepetition"] {
                let (mut app, sent) = slash_step(line, |app| {
                    app.world_mut()
                        .resource_mut::<crate::ViewerSettings>()
                        .0
                        .installed_client = InstalledClient::Titanium;
                    session::generation(
                        &mut app.world_mut().resource_mut::<OnlineState>(),
                        eq_client_core::GameDialect::Titanium,
                    );
                    session::news(
                        &mut app.world_mut().resource_mut::<OnlineState>(),
                        [WorldEvent::Rules(eq_client_core::rules::WorldRules {
                            petition_window: Some(on),
                            ..default()
                        })],
                    );
                    if !app.world().contains_resource::<crate::help::Help>() {
                        crate::help::install(app);
                    }
                    let mut shown = app.world_mut().resource_mut::<Shown>();
                    if initial_open {
                        shown.open(WindowId::Help);
                    } else {
                        shown.close(WindowId::Help);
                    }
                });
                frame_at(&mut app, 20);
                assert_eq!(
                    app.world().resource::<Shown>().displayed(WindowId::Help),
                    if on { !initial_open } else { initial_open }
                );
                if on {
                    assert_eq!(sent, []);
                } else {
                    assert_eq!(sent.len(), 1);
                    assert!(
                        matches!(&sent[0], ClientCommand::Report(Stamped { command, .. })
                        if matches!((line, command), ("viewpetition", eq_client_core::reports::ReportCommand::ViewPetition)
                            | ("deletepetition", eq_client_core::reports::ReportCommand::DeletePetition)))
                    );
                }
                assert_eq!(app.world().resource::<ChatState>().report_echo.len(), 0);
            }
        }
    }
}

#[test]
fn normal_script_petition_window_entry_ignores_words_without_a_packet_or_echo() {
    for on in [false, true] {
        for initial_open in [false, true] {
            for line in ["petition", "petition Synthetic words"] {
                let (mut app, sent) = slash_step(line, |app| {
                    session::generation(
                        &mut app.world_mut().resource_mut::<OnlineState>(),
                        eq_client_core::GameDialect::Titanium,
                    );
                    session::news(
                        &mut app.world_mut().resource_mut::<OnlineState>(),
                        [WorldEvent::Rules(eq_client_core::rules::WorldRules {
                            petition_window: Some(on),
                            ..default()
                        })],
                    );
                    if !app.world().contains_resource::<crate::help::Help>() {
                        crate::help::install(app);
                    }
                    let mut shown = app.world_mut().resource_mut::<Shown>();
                    if initial_open {
                        shown.open(WindowId::Help);
                    } else {
                        shown.close(WindowId::Help);
                    }
                });
                frame_at(&mut app, 20);
                assert_eq!(
                    app.world().resource::<Shown>().displayed(WindowId::Help),
                    if on { !initial_open } else { initial_open }
                );
                if !on && line != "petition" {
                    assert_eq!(sent.len(), 1);
                    assert!(matches!(&sent[0], ClientCommand::Report(Stamped { command:
                        eq_client_core::reports::ReportCommand::Petition { text }, .. })
                        if text == "Synthetic words"));
                    assert_eq!(app.world().resource::<ChatState>().report_echo.len(), 1);
                } else {
                    assert_eq!(sent, []);
                    assert_eq!(app.world().resource::<ChatState>().report_echo.len(), 0);
                }
                if on {
                    assert_eq!(
                        crate::chat::commands::testing::waiting::<crate::reports::ReportLine>(&app),
                        None
                    );
                }
                frame_at(&mut app, 180_000);
                assert_eq!(
                    app.world().resource::<Shown>().displayed(WindowId::Help),
                    if on { !initial_open } else { initial_open }
                );
            }
        }
    }
}

#[test]
fn fixed_qol_retired_options_are_not_script_click_targets() {
    for key in ["free_chase_tilt", "typed_reports"] {
        assert!(Program::parse(&format!("click(\"option\", \"{key}\")"), Path::new(".")).is_err());
    }
    assert!(Program::parse("click(\"option\", \"free_camera\")", Path::new(".")).is_ok());
}

#[test]
fn a_slash_departure_takes_the_typed_route_and_never_leaves_sooner() {
    for (line, departure) in [
        ("quit", crate::login::Departure::Login),
        ("exit", crate::login::Departure::Desktop),
        ("q", crate::login::Departure::Login),
    ] {
        let (app, sent) = slash_step(line, |_| ());
        // Nothing goes to the server from the step itself: the same
        // departure a typed line asks for is left for the frame's
        // `login::depart`, and the socials stop as they do when typed.
        assert_eq!(sent, [], "{line}");
        assert_eq!(
            crate::chat::commands::testing::waiting(&app),
            Some(&departure),
            "{line}"
        );
        let (mut typed, mut asks) = (ChatState::default(), Asks::default());
        let mut online = OnlineState::new(true);
        session::admit(&mut online, ADMISSION, session::player(7));
        crate::chat::commands::testing::typed(
            &format!("/{line}"),
            (&mut typed, &mut asks),
            &mut online,
            &Outbox::new(None),
            &eq_client_core::qol::Settings::default(),
        )
        .unwrap();
        assert_eq!(asks.waiting(), Some(&departure), "{line}");
        assert_eq!(
            asks.waiting::<crate::socials::Stop>(),
            crate::chat::commands::testing::waiting(&app),
            "{line}"
        );
    }
}

#[test]
fn a_named_or_numbered_skill_reaches_train_after_row_order_changes() {
    use crate::training::{Chosen, SkillRow, TrainButton};
    use eq_client_core::training::{
        TrainingOffer, TrainingRequest, TrainingSubject, TrainingUpdate,
    };
    for (source, index, available) in [
        ("click(\"training_skill\", \"Tracking\")", 0, true),
        ("click(\"training_skill\", 53)", 17, true),
        ("click(\"training_skill\", \"Tracking\")", 1, false),
    ] {
        let (mut app, rx) = app();
        app.add_systems(Update, crate::training::buttons.after(super::super::drive));
        session::news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [WorldEvent::Training(TrainingUpdate::Offered(
                TrainingOffer {
                    trainer: TARGET,
                    caps: vec![200; 100],
                    language_caps: vec![],
                    price_scale: None,
                },
            ))],
        );
        // Fresh admissions can draw the same subject at a different index.
        // Throwing deliberately occupies the old Tracking row.
        app.world_mut().spawn((
            Button,
            SkillRow {
                subject: TrainingSubject::Skill(51),
                index: 0,
            },
            super::laid_out(Vec2::new(240.0, 300.0), 40.0, 1),
        ));
        if available {
            app.world_mut().spawn((
                Button,
                SkillRow {
                    subject: TrainingSubject::Skill(53),
                    index,
                },
                super::laid_out(Vec2::new(240.0, 360.0), 40.0, 1),
            ));
        }
        let train = app.world_mut().spawn((Button, TrainButton)).id();
        start(&mut app, source);
        for ms in (0..=1_000).step_by(16) {
            frame_at(&mut app, ms);
        }
        assert!(rx.try_recv().is_err(), "selection alone sends no practice");
        if available {
            assert_eq!(
                app.world().resource::<RunStatus>().phase(),
                Phase::Completed
            );
            assert_eq!(
                app.world().resource::<Chosen>().0,
                Some(TrainingSubject::Skill(53))
            );
            crate::clicks::testing::click(&mut app, train);
            assert!(matches!(
                rx.try_recv(),
                Ok(ClientCommand::Skill(Stamped {
                    command: SkillCommand::Train {
                        request: TrainingRequest::PracticeAt {
                            trainer: TARGET,
                            subject: TrainingSubject::Skill(53)
                        },
                        ..
                    },
                    ..
                }))
            ));
        } else {
            assert_eq!(app.world().resource::<RunStatus>().phase(), Phase::Failed);
            assert_eq!(app.world().resource::<Chosen>().0, None);
            crate::clicks::testing::click(&mut app, train);
        }
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn a_language_script_target_matches_only_the_offered_language_bank() {
    use eq_client_core::training::TrainingSubject;
    let target = crate::script::ClickTarget::Training(crate::script::TrainingClick::Language(5));
    let ordinary = crate::training::SkillRow {
        subject: TrainingSubject::Skill(5),
        index: 0,
    };
    let language = crate::training::SkillRow {
        subject: TrainingSubject::Language(5),
        index: 1,
    };
    assert!(!super::super::dialog_control(
        target,
        (Some(&ordinary), false, None, None, None),
        None
    ));
    assert!(super::super::dialog_control(
        target,
        (Some(&language), false, None, None, None),
        None
    ));
    assert!(!super::super::dialog_control(
        target,
        (None, false, None, None, None),
        None
    ));
}

#[test]
fn the_titanium_social_forms_reach_the_chat_as_their_typed_lines_do() {
    // A script's step leaves the request the typed line leaves, for the
    // command's own handler to answer or refuse (checklist 6.505).
    fn left<T: eq_client_state::asks::Ask + PartialEq + std::fmt::Debug>(asks: &Asks, line: &str) {
        let typed = crate::chat::commands::testing::asked::<T>(line);
        assert!(typed.is_some(), "{line}");
        assert_eq!(asks.waiting(), typed.as_ref(), "{line}");
    }
    type Left = fn(&Asks, &str);
    let forms: [(&str, Left); 6] = [
        ("doability 11", left::<crate::abilities::Numbered>),
        ("memspellset nothing", left::<crate::spellbook::sets::Asked>),
        ("lootnodrop always", left::<crate::trade::no_drop::Wanted>),
        ("hidecorpses looted", left::<crate::corpses::Hide>),
        ("autoinventory", left::<crate::inventory::auto::Asked>),
        ("stopcast", left::<crate::slash::Asked>),
    ];
    for (source, left) in forms {
        let (mut app, rx) = app();
        start(&mut app, &format!("slash(\"{source}\")"));
        frame_at(&mut app, 0);
        left(app.world().resource::<Asks>(), &format!("/{source}"));
        assert!(
            app.world()
                .get_resource::<RunStatus>()
                .is_none_or(|status| status.phase() != Phase::Failed),
            "{source}"
        );
        assert!(rx.try_recv().is_err(), "{source}");
    }
}

#[test]
fn a_chat_pace_refusal_after_a_scripts_chat_fails_the_run() {
    let reason = "You are sending chat too fast. Wait 4 seconds.";
    let (mut app, rx) = app();
    let program = Program::parse("chat(\"say hello\")\nwait(5000)", Path::new(".")).unwrap();
    // A refusal from before the run's chat is no answer to it.
    app.world_mut().resource_mut::<ChatState>().paced =
        Some((std::time::Instant::now(), "an earlier line".into()));
    app.insert_resource(Script::from_program(program).local_session(true));
    frame_at(&mut app, 0);
    frame_at(&mut app, 10);
    assert_eq!(
        rx.try_recv().unwrap(),
        ClientCommand::SendChat(eq_client_core::OutboundChat::Say("hello".into()))
    );
    frame_at(&mut app, 20);
    assert_eq!(
        app.world().resource::<Script>().status().phase(),
        Phase::Running
    );
    // The session's pace held it: the step failed with the session's words.
    app.world_mut().resource_mut::<ChatState>().paced =
        Some((std::time::Instant::now(), reason.into()));
    frame_at(&mut app, 30);
    refused(&app, 1, reason);
    assert!(app.world().resource::<ChatState>().paced.is_none());
}

#[test]
fn a_burst_of_gm_lines_off_a_local_session_goes_as_typed_under_the_chat_pace() {
    // A script's `#` lines are a user's (6.584): on a session that is not a
    // local test one, each goes as the typed line, and the pace that holds
    // typed chat holds them, failing the run at the held line.
    let reason = "You are sending chat too fast. Wait 3 seconds.";
    let (mut app, rx) = app();
    let program = Program::parse(
        "gm(\"show zone_status\")\ngm(\"set invulnerable on\")\ngm(\"depop\")\nwait(5000)",
        Path::new("."),
    )
    .unwrap();
    app.insert_resource(Script::from_program(program));
    let mut sent = Vec::new();
    for ms in (0..=1_000).step_by(10) {
        frame_at(&mut app, ms);
        sent.extend(rx.try_iter());
    }
    assert_eq!(
        sent,
        ["#show zone_status", "#set invulnerable on", "#depop"]
            .map(|line| ClientCommand::SendChat(eq_client_core::OutboundChat::Say(line.into())))
    );
    app.world_mut().resource_mut::<ChatState>().paced =
        Some((std::time::Instant::now(), reason.into()));
    frame_at(&mut app, 1_010);
    refused(&app, 3, reason);
}

#[test]
fn a_chat_pace_refusal_after_a_gm_or_typed_say_fails_it_but_not_after_an_emote() {
    let reason = "You are sending chat too fast. Wait 2 seconds.";
    for (source, chats) in [
        ("gm(\"stun 8000\")\nwait(5000)", true),
        // A slash step runs a typed line, so a typed chat word meets the pace.
        ("slash(\"say hello\")\nwait(5000)", true),
        ("slash(\"emote waves\")\nwait(5000)", false),
    ] {
        let (mut app, rx) = app();
        let program = Program::parse(source, Path::new(".")).unwrap();
        app.insert_resource(Script::from_program(program).local_session(true));
        frame_at(&mut app, 0);
        frame_at(&mut app, 10);
        let sent = rx.try_recv();
        assert_eq!(
            sent.as_ref().is_ok_and(|command| matches!(
                command,
                ClientCommand::SendChat(_)
                    | ClientCommand::Chat(Stamped {
                        command: ChatCommand::InAdmission { .. },
                        ..
                    })
            )),
            chats,
            "{source}: {sent:?}"
        );
        frame_at(&mut app, 20);
        app.world_mut().resource_mut::<ChatState>().paced =
            Some((std::time::Instant::now(), reason.into()));
        frame_at(&mut app, 30);
        if chats {
            refused(&app, 1, reason);
        } else {
            // An emote is no chat send: the pace never holds it, so the
            // refusal is another line's.
            assert_eq!(
                app.world().resource::<Script>().status().phase(),
                Phase::Running,
                "{source}"
            );
        }
    }
}

#[test]
fn normal_script_help_lists_locally_once_and_keeps_petition_commands_for_both_roles() {
    use eq_client_core::{GameDialect, reports::ReportCommand};
    for gm in [false, true] {
        let (mut app, receiver) = app();
        let mut player = session::player(7);
        player.appearance.titanium_gm = Some(u32::from(gm));
        player.listing.game_master = gm;
        session::admit(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            ADMISSION,
            player,
        );
        session::generation(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            GameDialect::Titanium,
        );
        app.add_systems(Update, crate::commands::help::answer);
        start(
            &mut app,
            "slash(\"help normal\")\nslash(\"petition Synthetic request\")\nslash(\"viewpetition\")\nslash(\"deletepetition\")",
        );
        let zone = app
            .world()
            .resource::<OnlineState>()
            .world()
            .zone()
            .to_owned();
        app.world_mut()
            .resource_mut::<Script>()
            .progress
            .expected_world = Some(crate::script::ExpectedWorld {
            admission_id: ADMISSION,
            zone,
        });
        for ms in (0..=500).step_by(16) {
            frame_at(&mut app, ms);
        }
        assert_eq!(
            app.world().resource::<RunStatus>().phase(),
            Phase::Completed
        );
        let sent: Vec<_> = receiver
            .try_iter()
            .map(|command| {
                let ClientCommand::Report(Stamped { stamp, command }) = command else {
                    panic!("expected a petition command")
                };
                assert_eq!(stamp.session_id, ADMISSION);
                command
            })
            .collect();
        assert_eq!(
            sent,
            [
                ReportCommand::Petition {
                    text: "Synthetic request".into()
                },
                ReportCommand::ViewPetition,
                ReportCommand::DeletePetition
            ]
        );
        let chat = app.world().resource::<ChatState>();
        let rows = chat.history.lines(eq_client_core::chat::ChatTab::All);
        assert_eq!(rows.len(), 153);
        assert_eq!(rows[1].1.message.text, "-".repeat(80));
        assert!(rows.iter().all(|(_, row)| row.message_type == Some(0x111)));
        for name in [
            "/petition",
            "/viewpetition",
            "/deletepetition",
            "/selfkill",
            "/adventure",
        ] {
            assert!(
                rows.iter()
                    .any(|(_, row)| row.message.text == format!("  {name}"))
            );
        }
        let revision = chat.history.revision();
        frame_at(&mut app, 180_000);
        assert_eq!(
            app.world().resource::<ChatState>().history.revision(),
            revision
        );
        assert!(receiver.try_recv().is_err());
    }
}

#[test]
fn normal_script_help_uses_localized_usage_and_category_without_sending() {
    for (line, expected) in [
        ("help OrDiNaRy", 153),
        ("help", 6),
        ("help normal", 6),
        ("help ordinary extra", 6),
    ] {
        let (mut app, receiver) = app();
        session::generation(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            eq_client_core::GameDialect::Titanium,
        );
        app.insert_resource(crate::hud::messages::Messages::parse("EQST0002\n0 0\n13120 ordinary\n13131 synthetic heading\n13125 usage-one\n13126 usage-two\n13127 usage-three\n13128 usage-four\n13129 usage-five\n13130 usage-six\n"));
        app.add_systems(Update, crate::commands::help::answer);
        start(&mut app, &format!("slash(\"{line}\")"));
        let zone = app
            .world()
            .resource::<OnlineState>()
            .world()
            .zone()
            .to_owned();
        app.world_mut()
            .resource_mut::<Script>()
            .progress
            .expected_world = Some(crate::script::ExpectedWorld {
            admission_id: ADMISSION,
            zone,
        });
        for ms in (0..=100).step_by(10) {
            frame_at(&mut app, ms);
        }
        assert_eq!(
            app.world().resource::<RunStatus>().phase(),
            Phase::Completed
        );
        let chat = app.world().resource::<ChatState>();
        let rows = chat.history.lines(eq_client_core::chat::ChatTab::All);
        assert_eq!(rows.len(), expected, "{line}");
        assert_eq!(
            rows[0].1.message.text,
            if expected == 6 {
                "usage-one"
            } else {
                "synthetic heading"
            }
        );
        assert_eq!(rows[0].1.source, Source::Official);
        assert!(receiver.try_recv().is_err());
        let revision = chat.history.revision();
        frame_at(&mut app, 180_000);
        assert_eq!(
            app.world().resource::<ChatState>().history.revision(),
            revision
        );
    }
}
