use super::*;
use crate::keys::Holder;
use bevy::window::PrimaryWindow;
mod slash_help;
mod spell_scribe;
use bevy::{
    ecs::system::RunSystemOnce,
    text::{ComputedTextBlock, LineBreak, RunGeometry, TextBounds, TextLayoutInfo, TextPipeline},
    ui::ComputedStackIndex,
};
use commands::testing::asked;
use eq_client_core::abilities::{AbilityAnswer, SkillCommand};
use eq_client_core::chat::ChatCommand;
use eq_client_core::reports::ReportCommand;
use eq_client_core::stamp::Stamped;
use eq_client_core::{
    CastAnswer, CastCommand, ClientCommand, LeaveCommand, OutboundChat, PostureCommand,
    corpses::CorpseCommand,
    group::GroupCommand,
    listing::ListingCommand,
    pets::PetRequest,
    socials::SocialCommand,
    stamp::{Admitted, Stamp},
    who::WhoCommand,
};
use eq_client_state::asks::Asks;
use outbound::outbound;

/// Sends the line the chat holds, and gives what it asks for.
fn submit(
    chat: &mut ChatState,
    typing: &mut crate::keys::Typing,
    online: &mut OnlineState,
    outbox: &crate::outbox::Outbox,
) -> Asks {
    let mut asks = Asks::default();
    submit_draft(
        typing,
        &mut commands::Runner {
            chat,
            asks: &mut asks,
            commands: &crate::slash_commands::all(),
            online,
            outbox,
            qol: &Settings::default(),
        },
    );
    asks
}

/// The zone listing a typed line asks for.
fn zone_who(line: &str) -> Option<eq_client_core::who::WhoFilter> {
    asked::<crate::who::Zone>(line).map(|asked| asked.0)
}

fn overlapping_tell_windows() -> (App, std::sync::mpsc::Receiver<ClientCommand>, Entity) {
    use bevy::input::mouse::{MouseButtonInput, mouse_button_input_system};
    let (mut app, receiver) = slash_app(true);
    app.add_message::<MouseButtonInput>()
        .add_systems(PreUpdate, mouse_button_input_system);
    let peers = {
        let mut chat = app.world_mut().resource_mut::<ChatState>();
        chat.tells.enabled = true;
        let online = OnlineState::new(true);
        for name in ["Ayla", "Bren"] {
            let mut line = system_line(Said::official("hello"));
            line.source = Source::Server;
            line.channel = ChannelName::Tell;
            line.sender = Some(name.to_owned());
            chat.receive(line, &online);
        }
        chat.groups.detached().collect::<Vec<_>>()
    };
    let window = app
        .world_mut()
        .spawn((Window::default(), PrimaryWindow))
        .id();
    {
        let mut chat = app.world_mut().resource_mut::<ChatState>();
        chat.groups.focus(peers[0]);
        chat.sync_draft_owner();
        chat.draft.replace("draft for Ayla");
    }
    for ((peer, shift), stack) in peers
        .iter()
        .zip([Vec2::ZERO, Vec2::new(20., 11.)])
        .zip([2, 6])
    {
        let panel = app
            .world_mut()
            .spawn((
                Panel,
                InGroup(*peer),
                crate::windows::Frame::default(),
                UiGlobalTransform::from_translation(Vec2::new(210., 101.) + shift),
                ComputedNode {
                    size: Vec2::new(420., 202.),
                    ..default()
                },
                ComputedStackIndex(stack),
                InheritedVisibility::VISIBLE,
            ))
            .id();
        app.world_mut()
            .commands()
            .entity(panel)
            .with_children(|row| {
                skinned_input(row, Node::default(), *peer);
            });
        app.world_mut().flush();
        let mut boxes = app
            .world_mut()
            .query_filtered::<(Entity, &InGroup), With<InputBox>>();
        let (entity, _) = boxes
            .iter(app.world())
            .find(|(_, group)| group.0 == *peer)
            .unwrap();
        app.world_mut().entity_mut(entity).insert((
            ComputedNode {
                size: Vec2::new(200.0, 24.0),
                ..default()
            },
            UiGlobalTransform::from_translation(Vec2::new(100.0, 175.) + shift),
            ComputedStackIndex(stack + 1),
            InheritedVisibility::VISIBLE,
        ));
        if Some(peer) == peers.first() {
            app.world_mut()
                .entity_mut(entity)
                .insert(Interaction::Pressed);
        } else {
            // A skin surface in the same frame can be above the editor
            // without being a child of its Button.
            app.world_mut().spawn((
                crate::windows::KeepsPress,
                ChildOf(panel),
                ComputedNode {
                    size: Vec2::new(95., 25.),
                    ..default()
                },
                UiGlobalTransform::from_translation(Vec2::new(120., 186.)),
                ComputedStackIndex(stack + 2),
                InheritedVisibility::VISIBLE,
            ));
        }
    }
    (app, receiver, window)
}

fn press_tell_at(app: &mut App, window: Entity, x: f64, y: f64) {
    use bevy::input::mouse::MouseButtonInput;
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .set_physical_cursor_position(Some(bevy::math::DVec2::new(x, y)));
    for state in [
        bevy::input::ButtonState::Pressed,
        bevy::input::ButtonState::Released,
    ] {
        app.world_mut().write_message(MouseButtonInput {
            button: MouseButton::Left,
            state,
            window,
        });
    }
    app.update();
}

#[test]
fn clicking_the_second_tell_editor_changes_the_recipient_before_enter() {
    for click_body_first in [false, true] {
        let (mut app, receiver, window) = overlapping_tell_windows();
        if click_body_first {
            press_tell_at(&mut app, window, 22.0, 170.0);
            let typing = app.world().resource::<crate::keys::Typing>();
            let chat = app.world().resource::<ChatState>();
            assert!(!typing.composing);
            assert_eq!(chat.editor_line("reply"), "/tell Bren reply");
        }
        press_tell_at(&mut app, window, 75.0, 182.0);
        let typing = app.world().resource::<crate::keys::Typing>();
        assert!(typing.composing);
        let chat = app.world().resource::<ChatState>();
        assert_eq!(chat.editor_line("reply"), "/tell Bren reply");
        assert_eq!(chat.input_report(Some(typing))["tell_recipient"], "Bren");
        assert_eq!(chat.draft(), "");
        for (code, key, text) in [
            (KeyCode::KeyY, Key::Character("y".into()), Some("y".into())),
            (KeyCode::KeyO, Key::Character("o".into()), Some("o".into())),
            (KeyCode::Enter, Key::Enter, None),
        ] {
            app.world_mut().write_message(KeyboardInput {
                key_code: code,
                logical_key: key,
                text,
                window,
                repeat: false,
                state: bevy::input::ButtonState::Pressed,
            });
        }
        app.update();
        let sent = match receiver.try_recv().unwrap() {
            ClientCommand::SendChat(message)
            | ClientCommand::Chat(Stamped {
                command: ChatCommand::InAdmission { message, .. },
                ..
            }) => message,
            other => panic!("expected a tell, got {other:?}"),
        };
        assert_eq!(
            sent,
            OutboundChat::Tell {
                recipient: "Bren".into(),
                message: "yo".into()
            }
        );
        assert!(receiver.try_recv().is_err());
        press_tell_at(&mut app, window, 10.0, 175.0);
        let chat = app.world().resource::<ChatState>();
        assert_eq!(chat.editor_line("reply"), "/tell Ayla reply");
        assert_eq!(chat.draft(), "draft for Ayla");
    }
}

#[test]
fn tell_windows_separate_recipients_drafts_and_session_state() {
    let online = OnlineState::new(true);
    let mut chat = ChatState {
        tells: TellWindows {
            enabled: true,
            ..Default::default()
        },
        ..Default::default()
    };
    chat.draft.replace("ordinary draft");
    for name in ["Ayla", "Bren", "ayla"] {
        let mut line = system_line(Said::official("hello"));
        line.source = Source::Server;
        line.channel = ChannelName::Tell;
        line.sender = Some(name.to_owned());
        chat.receive(line, &online);
    }
    let peers: Vec<_> = chat.groups.detached().collect();
    assert_eq!(peers.len(), 2);
    assert_eq!(chat.groups.owner(), WindowId::Chat);
    assert_eq!(chat.history.lines(ChatTab::Tell).len(), 3);
    assert!(chat.groups.focus(peers[0]));
    chat.sync_draft_owner();
    chat.draft.replace("private draft");
    assert_eq!(
        chat.editor_line(chat.draft.text()),
        "/tell Ayla private draft"
    );
    assert!(chat.groups.focus(peers[1]));
    chat.sync_draft_owner();
    assert_eq!(chat.draft.text(), "");
    assert_eq!(chat.editor_line("/who"), "/who");
    assert!(chat.groups.focus(peers[0]));
    chat.sync_draft_owner();
    assert_eq!(chat.draft.text(), "private draft");
    chat.end_session();
    assert_eq!(chat.groups.detached().count(), 0);
    assert_eq!(chat.draft.text(), "ordinary draft");
}

#[test]
fn input_report_preserves_unknown_and_omits_the_private_draft() {
    let mut chat = ChatState::default();
    chat.draft.replace("private draft contents");
    assert_eq!(chat.input_report(None), serde_json::Value::Null);
    let mut typing = crate::keys::Typing::default();
    assert_eq!(
        chat.input_report(Some(&typing)),
        serde_json::json!({
            "composing": false,
            "composition_window": null,
            "owner_window": { "kind": "main" },
            "tell_recipient": null,
            "other_text_input_active": false,
        })
    );
    typing.composing = true;
    typing.set(Holder::Quantity, true);
    let report = chat.input_report(Some(&typing));
    assert_eq!(report["composing"], true);
    assert_eq!(
        report["composition_window"],
        serde_json::json!({"kind": "main"})
    );
    assert_eq!(report["other_text_input_active"], true);
    assert!(!report.to_string().contains("private draft contents"));
    assert_eq!(chat.draft(), "private draft contents");
    assert!(typing.composing && typing.has(Holder::Quantity));
}

#[test]
fn input_report_names_the_detached_composition_window_only_while_composing() {
    let mut chat = ChatState::default();
    let WindowId::ChatGroup(slot) = chat.groups.detach(WindowId::Chat, ChatTab::Group).unwrap()
    else {
        panic!("expected a detached chat group")
    };
    let mut typing = crate::keys::Typing::composing();
    assert_eq!(
        chat.input_report(Some(&typing))["composition_window"],
        serde_json::json!({"kind": "detached", "slot": slot})
    );
    typing.composing = false;
    assert_eq!(
        chat.input_report(Some(&typing))["composition_window"],
        serde_json::Value::Null
    );
    assert_eq!(chat.groups.owner(), WindowId::ChatGroup(slot));
}

#[test]
fn a_filter_command_shows_the_filters_page_and_sends_nothing() {
    let mut asks = Asks::default();
    // eqgame.exe 0x46a245 reads no words (R49-2a).
    for line in ["/filter", "/FILTER", "/filter ooc off"] {
        let mut state = ChatState::default();
        assert!(
            matches!(
                commands::testing::request(line, (&mut state, &mut asks)),
                Some(Ok(()))
            ),
            "{line}"
        );
        assert!(
            asks.take::<crate::options_windows::FilterPage>().is_some(),
            "{line}"
        );
    }
}

#[test]
fn only_chat_channels_ask_for_a_message_on_a_bare_slash_command() {
    for name in ["say", "auction", "ooc", "guildsay", "gsay", "shout", "rsay"] {
        for rest in ["", "   "] {
            assert_eq!(
                outbound(ChatTab::All, &format!("/{name}{rest}")).unwrap_err(),
                "Type a message after the channel command",
            );
        }
        assert!(outbound(ChatTab::All, &format!("/{name} hello")).is_ok());
    }
    for name in ["help", "played", "unknown"] {
        assert_eq!(
            outbound(ChatTab::All, &format!("/{name}")).unwrap_err(),
            format!("This client does not take /{name} that way yet."),
        );
    }
    assert_eq!(
        outbound(ChatTab::All, "/tell").unwrap_err(),
        "Use /tell Name message",
    );
}

#[test]
fn a_new_character_session_can_show_the_same_guild_motd_again() {
    let online = OnlineState::new(true);
    let mut chat = ChatState::default();
    let motd = |channel, text: &str| {
        let mut line = system_line(text);
        line.channel = channel;
        line.source = Source::Server;
        line
    };
    chat.receive(motd(ChannelName::GuildMotd, "Welcome"), &online);
    let first = chat.history.revision();
    chat.receive(motd(ChannelName::GuildMotd, "Welcome"), &online);
    assert_eq!(chat.history.revision(), first);
    chat.receive(motd(ChannelName::GuildMotdReply, "Welcome"), &online);
    assert_eq!(chat.history.revision(), first + 1);
    chat.end_session();
    chat.receive(motd(ChannelName::GuildMotd, "Welcome"), &online);
    assert_eq!(chat.history.revision(), first + 2);
    chat.receive(motd(ChannelName::GuildMotd, ""), &online);
    assert_eq!(chat.history.revision(), first + 2);
}

#[test]
fn random_rolls_to_100_to_one_number_or_between_two() {
    assert_eq!(crate::game_commands::random_range(""), Ok((0, 100)));
    assert_eq!(crate::game_commands::random_range("6"), Ok((0, 6)));
    assert_eq!(crate::game_commands::random_range(" 10  20 "), Ok((10, 20)));
    assert!(crate::game_commands::random_range("1 2 3").is_err());
    assert!(crate::game_commands::random_range("six").is_err());
}

#[test]
fn a_refusal_repeated_at_once_is_said_once() {
    let mut state = ChatState::default();
    let said = |state: &ChatState| state.history.lines(ChatTab::All).len();
    let now = std::time::Instant::now();
    state.refuse_at("Too far away".into(), now);
    state.refuse_at("Too far away".into(), now + REPEATED / 2);
    assert_eq!(said(&state), 1);
    state.refuse_at("Too far away".into(), now + REPEATED);
    assert_eq!(said(&state), 2);
    state.refuse_at("Locked".into(), now + REPEATED);
    state.refuse_at("".into(), now + REPEATED);
    assert_eq!(said(&state), 3);
    // A refusal keeps whose words it is in.
    state.refuse_at(Said::official("Closer, please."), now + REPEATED);
    assert_eq!(
        state
            .history
            .lines(ChatTab::All)
            .last()
            .map(|(_, line)| line.source),
        Some(Source::Official)
    );
}

/// The entries shown in the chat window, in order.
fn column(app: &mut App) -> Vec<Entity> {
    let mut query = app
        .world_mut()
        .query_filtered::<Option<&Children>, With<Content>>();
    query
        .single(app.world())
        .unwrap()
        .map(|children| children.to_vec())
        .unwrap_or_default()
}

/// The text of each line shown, item links included.
fn shown(app: &mut App) -> Vec<String> {
    let lines = column(app);
    let world = app.world();
    lines
        .into_iter()
        .map(|line| {
            let mut text = world.get::<Text>(line).unwrap().0.clone();
            for child in world.get::<Children>(line).into_iter().flatten() {
                if let Some(span) = world.get::<TextSpan>(*child) {
                    text.push_str(&span.0);
                }
            }
            text
        })
        .collect()
}

#[test]
fn new_lines_join_the_ones_shown_and_evicted_lines_leave() {
    let mut app = App::new();
    crate::keys::testing::install(&mut app);
    app.init_resource::<ChatState>()
        .init_resource::<Asks>()
        .insert_resource(crate::slash_commands::all())
        .init_resource::<crate::options::OptionsState>()
        .insert_resource(crate::online::OnlineState::new(false))
        .add_systems(Update, refresh);
    app.world_mut().spawn(Content::default());
    app.update();
    let empty = column(&mut app);
    assert_eq!(empty.len(), 1);
    assert!(app.world().get::<Placeholder>(empty[0]).is_some());

    let push = |app: &mut App, count| {
        let mut state = app.world_mut().resource_mut::<ChatState>();
        for _ in 0..count {
            state.history.push(system_line("Synthetic line"));
        }
        app.update();
    };
    push(&mut app, 1);
    let first = column(&mut app);
    assert_eq!(first.len(), 1);
    assert!(app.world().get::<LineId>(first[0]).is_some());

    // A channel keeps 200 lines, so the first one leaves.
    push(&mut app, 200);
    let lines = column(&mut app);
    assert!(!lines.contains(&first[0]));
    let ids: Vec<u64> = lines
        .iter()
        .map(|line| app.world().get::<LineId>(*line).unwrap().0)
        .collect();
    let history: Vec<u64> = app
        .world()
        .resource::<ChatState>()
        .history
        .lines(ChatTab::All)
        .iter()
        .map(|(id, _)| *id)
        .collect();
    assert_eq!(ids, history);

    // A new line keeps every line already drawn.
    push(&mut app, 1);
    let after = column(&mut app);
    assert_eq!(after.len(), 200);
    assert_eq!(after[..199], lines[1..]);
}

#[test]
fn with_times_on_each_line_starts_with_the_time_it_arrived() {
    use eq_client_core::options::Toggle;
    let mut app = App::new();
    crate::keys::testing::install(&mut app);
    app.init_resource::<ChatState>()
        .init_resource::<Asks>()
        .insert_resource(crate::slash_commands::all())
        .init_resource::<crate::options::OptionsState>()
        .insert_resource(crate::online::OnlineState::new(false))
        .add_systems(Update, refresh);
    app.world_mut().spawn(Content::default());
    let at = jiff::civil::date(2026, 10, 3).at(17, 42, 5, 0);
    let auction = crate::preview::chat_lines()
        .into_iter()
        .find(|line| line.channel == ChannelName::Auction)
        .unwrap();
    app.world_mut()
        .resource_mut::<ChatState>()
        .history
        .push_at(auction, at);
    app.update();
    let line = "Preview (auction): WTS Fine Steel Long Sword - send a tell.";
    assert_eq!(shown(&mut app), [line]);
    let times = |app: &mut App, on| {
        app.world_mut()
            .resource_mut::<crate::options::OptionsState>()
            .options
            .set(Toggle::Qol(Fix::ShowTimesInChat), on);
        app.update();
        shown(app)
    };
    // Turned on, the lines already shown are drawn again with their
    // times, and a link keeps the item's words.
    assert_eq!(times(&mut app, true), [format!("[17:42:05] {line}")]);
    let mut links = app
        .world_mut()
        .query::<(&TextSpan, &super::super::items::ItemButton)>();
    let spans: Vec<_> = links
        .iter(app.world())
        .map(|(span, link)| (span.0.clone(), link.item_id()))
        .collect();
    assert_eq!(spans, [("Fine Steel Long Sword".to_owned(), 42)]);
    // Turned off, they read as the official client's do.
    assert_eq!(times(&mut app, false), [line]);
}

#[test]
fn target_requests_are_names_not_chat() {
    let target = |line| asked::<crate::target::Named>(line).map(|asked| asked.0);
    assert_eq!(target("/target a_cave rat"), Some("a cave rat".into()));
    assert_eq!(target("/TARGET Arias"), Some("Arias".into()));
    assert_eq!(target("/target  "), Some(String::new()));
    assert_eq!(target("/targetx rat"), None);
    assert_eq!(target("target rat"), None);
}

#[test]
fn typed_follow_dispatches_npc_pursuit_without_chat_or_a_group() {
    let (mut app, receiver) = slash_app(true);
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        crate::online::testing::spawn_entry(&mut online, 5, crate::online::testing::pet(5, 0));
        online.select_target(Some(5));
    }
    send_typed(&mut app, "/follow");
    assert!(
        app.world_mut()
            .resource_mut::<Asks>()
            .take::<crate::motion::Follow>()
            .is_some()
    );
    let online = app.world().resource::<OnlineState>();
    assert!(eq_client_movement::follow::start(online.world(), true).is_ok());
    assert!(receiver.try_recv().is_err());
}

#[test]
fn deferred_gameplay_requests_keep_scope_and_native_replacements_clear_it() {
    use bevy::ecs::system::RunSystemOnce;
    let mut app = crate::testing::app();
    let mut online = super::super::online::OnlineState::new(true);
    crate::online::testing::admit(&mut online, 1, crate::online::testing::player(7));
    let outbox = crate::outbox::Outbox::new(None);
    let mut chat = ChatState::default();
    let mut asks = Asks::default();
    let scoped = outbox.for_script(Some(1));
    for line in [
        "/target Scoped",
        "/guildmotd scoped",
        "/split 0 0 0 1",
        "/follow",
    ] {
        commands::testing::typed(
            line,
            (&mut chat, &mut asks),
            &mut online,
            &scoped,
            &Settings::default(),
        )
        .unwrap();
    }
    assert!(
        asks.waiting::<crate::target::Named>().is_some()
            && asks.waiting::<crate::guild::Command>().is_some()
            && asks.waiting::<crate::sharing::Command>().is_some()
            && asks.waiting::<crate::motion::Follow>().is_some()
    );
    // Replacing just the guild intent through the original native outbox
    // leaves that one ordinary, even while the scoped facade still exists.
    commands::testing::typed(
        "/guildmotd native",
        (&mut chat, &mut asks),
        &mut online,
        &outbox,
        &Settings::default(),
    )
    .unwrap();
    crate::online::testing::admit(&mut online, 2, crate::online::testing::player(7));
    app.insert_resource(online)
        .insert_resource(chat)
        .insert_resource(asks);
    app.world_mut()
        .run_system_once(commands::withdraw_stale)
        .unwrap();
    let mut asks = app.world_mut().resource_mut::<Asks>();
    assert!(
        asks.waiting::<crate::target::Named>().is_none()
            && asks.waiting::<crate::sharing::Command>().is_none()
            && asks.waiting::<crate::motion::Follow>().is_none()
    );
    assert_eq!(
        asks.take::<crate::guild::Command>(),
        Some(crate::guild::Command::SetMotd("native".into()))
    );
}

#[test]
fn a_bare_slash_is_who_with_the_same_words() {
    let typed_command = |line| crate::commands::spelled(line).unwrap();
    assert_eq!(typed_command("/"), "/who");
    assert_eq!(typed_command("/ wiz"), "/who wiz");
    assert_eq!(typed_command("/ all wiz 50 60"), "/who all wiz 50 60");
    for unchanged in ["/say hi", "/who", "hello", "/camp desktop"] {
        assert_eq!(typed_command(unchanged), unchanged);
    }
    assert_eq!(
        zone_who(&typed_command("/")),
        Some(eq_client_core::who::WhoFilter::default())
    );
    assert_eq!(
        zone_who(&typed_command("/ wiz")),
        Some(eq_client_core::who::WhoFilter {
            class: Some(12),
            ..eq_client_core::who::WhoFilter::default()
        })
    );

    let mut online = super::super::online::OnlineState::new(true);
    let (queue, received) = std::sync::mpsc::sync_channel(4);
    let outbox = crate::outbox::Outbox::new(Some(queue));
    crate::online::testing::admit(&mut online, 4, crate::online::testing::player(12));
    assert!(matches!(
        crate::game_commands::game_commands(
            &typed_command("/ all wiz 50 60"),
            &online,
            &outbox,
            &Settings::default()
        )
        .unwrap()
        .unwrap()
        .as_slice(),
        [ClientCommand::Who(Stamped {
            stamp: Stamp { session_id: 4, .. },
            command: WhoCommand::All {
                filter: eq_client_core::who::WhoFilter {
                    class: Some(12),
                    levels: Some((50, 60)),
                    ..
                }
            }
        })]
    ));

    // Typed, a bare `/` lists the zone as `/who` does, with no refusal.
    let mut state = ChatState::default();
    let mut typing = crate::keys::Typing::default();
    state.draft.replace("/");
    let mut asks = submit(&mut state, &mut typing, &mut online, &outbox);
    assert_eq!(
        asks.take(),
        Some(crate::who::Zone(eq_client_core::who::WhoFilter::default()))
    );
    assert!(state.history.lines(ChatTab::All).is_empty());
    assert_eq!(state.draft.text(), "");
    assert!(received.try_recv().is_err());
}

#[test]
fn plain_who_lists_the_zone_and_who_all_asks_the_world() {
    assert_eq!(
        zone_who("/who wiz"),
        Some(eq_client_core::who::WhoFilter {
            class: Some(12),
            ..eq_client_core::who::WhoFilter::default()
        })
    );
    assert_eq!(
        zone_who("/WHO"),
        Some(eq_client_core::who::WhoFilter::default())
    );
    assert_eq!(zone_who("/who all"), None);
    assert_eq!(zone_who("/whoever"), None);
    assert!(matches!(
        commands::testing::request(
            "/who 1 2 3",
            (&mut ChatState::default(), &mut Asks::default())
        ),
        Some(Err(_))
    ));
}

#[test]
fn asking_for_the_members_of_no_guild_says_so_and_still_looks() {
    let (mut app, receiver) = slash_app(true);
    app.add_plugins(crate::who::WhoPlugin);
    let told = |app: &mut App| {
        app.update();
        let mut chat = app.world_mut().resource_mut::<ChatState>();
        let told = chat
            .history
            .lines(ChatTab::All)
            .iter()
            .filter(|(_, line)| line.message_type == Some(0x111))
            .map(|(_, line)| line.message.text.clone())
            .collect::<Vec<_>>();
        chat.history = ChatHistory::default();
        told
    };
    let line = "You aren't in a guild, so you can't list its members.";
    send_typed(&mut app, "/who all GUILD");
    assert_eq!(told(&mut app), [line]);
    let sent = receiver.try_recv().unwrap();
    let ClientCommand::Who(Stamped {
        command: WhoCommand::All { filter },
        ..
    }) = sent
    else {
        panic!("{sent:?}");
    };
    assert_eq!((filter.guild, &*filter.text), (None, "guild"));
    // The zone's own list says it too, and asks the world nothing.
    send_typed(&mut app, "/who guild");
    assert_eq!(told(&mut app), [line]);
    // Any other word says nothing of guilds.
    send_typed(&mut app, "/who guilds");
    assert_eq!(told(&mut app), [""; 0]);
    assert!(receiver.try_recv().is_err());
}

#[test]
fn departure_requires_an_exact_alias_without_arguments() {
    use crate::login::Departure;

    for name in ["/ex", "/EXI", "/exit"] {
        assert_eq!(
            crate::login::typed_departure(name),
            Some(Ok(Departure::Desktop))
        );
    }
    for name in ["/q", "/Qu", "/qui", "/QUIT"] {
        assert_eq!(
            crate::login::typed_departure(name),
            Some(Ok(Departure::Login))
        );
    }
    for unrelated in [
        "/e",
        "/exits",
        "/exitnow",
        "/quick",
        "/quitter",
        "/camp desktop",
    ] {
        assert_eq!(crate::login::typed_departure(unrelated), None);
    }
    for invalid in ["/exit desktop", "/qu now", "/QUIT\tnow"] {
        assert!(matches!(
            crate::login::typed_departure(invalid),
            Some(Err(_))
        ));
    }
}

/// The front end must move on before this worker finishes.
struct Stopping(std::sync::Arc<std::sync::atomic::AtomicBool>);

impl crate::login::Worker for Stopping {
    fn stop(&self) {
        self.0.store(true, std::sync::atomic::Ordering::SeqCst);
    }
    fn finished(&self) -> bool {
        false
    }
    fn reason(&self) -> Option<String> {
        None
    }
    fn closed(&self) -> bool {
        false
    }
}

fn enter_draft(app: &mut App, draft: &str) {
    let world = app.world_mut();
    world.resource_mut::<ChatState>().draft.replace(draft);
    world.resource_mut::<crate::keys::Typing>().composing = true;
    world
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Enter);
    world.write_message(KeyboardInput {
        key_code: KeyCode::Enter,
        logical_key: Key::Enter,
        state: bevy::input::ButtonState::Pressed,
        text: None,
        repeat: false,
        window: Entity::PLACEHOLDER,
    });
    app.update();
}

#[test]
fn stop_song_is_a_scoped_bard_action_through_the_game_command_path() {
    let mut online = super::super::online::OnlineState::new(true);
    let (queue, received) = std::sync::mpsc::sync_channel(2);
    let outbox = crate::outbox::Outbox::new(Some(queue));
    let qol = Settings::default();
    let mut player = super::super::online::testing::player(7);
    super::super::online::testing::admit(&mut online, 4, player.clone());
    assert!(commands::testing::game("/stopsong", &mut online, &outbox, &qol).is_err());

    player.class = Some(8);
    super::super::online::testing::admit(&mut online, 5, player);
    assert!(commands::testing::game("/stopsong now", &mut online, &outbox, &qol).is_err());
    assert!(received.try_recv().is_err());
    commands::testing::game("/StopSong", &mut online, &outbox, &qol).unwrap();
    assert!(matches!(
        received.try_recv(),
        Ok(ClientCommand::Casting(Stamped {
            stamp: Stamp { session_id: 5, .. },
            command: CastCommand::StopSong
        }))
    ));
}

#[test]
fn stop_tracking_stops_and_closes_the_track_window() {
    use eq_client_core::{WorldEvent, abilities::Ability, tracking::TrackAction};
    let mut online = super::super::online::OnlineState::new(true);
    let (queue, received) = std::sync::mpsc::sync_channel(2);
    let outbox = crate::outbox::Outbox::new(Some(queue));
    super::super::online::testing::admit(&mut online, 5, super::super::online::testing::player(7));
    super::super::online::testing::news(
        &mut online,
        [WorldEvent::AbilityAnswer(Admitted {
            session_id: 5,
            event: AbilityAnswer::Used {
                ability: Ability::Tracking,
                ready_in: std::time::Duration::from_secs(10),
                string_id: None,
            },
        })],
    );
    assert!(online.world().track_window().open);
    commands::testing::game("/stoptracking", &mut online, &outbox, &Settings::default()).unwrap();
    assert!(matches!(
        received.try_recv(),
        Ok(ClientCommand::Skill(Stamped {
            stamp: Stamp { session_id: 5, .. },
            command: SkillCommand::Track {
                action: TrackAction::Stop
            }
        }))
    ));
    assert!(!online.world().track_window().open);
}

/// An admitted player (spawn 7) and, around them, a player named
/// `name` (spawn 8), an NPC (9), a player corpse (10) and the player's
/// pet (11).
fn with_others(name: &str) -> super::super::online::OnlineState {
    use super::super::online::{OnlineState, testing};
    use eq_client_core::{Capability, SpawnKind, SpawnState, WorldEvent};
    let mut online = OnlineState::new(true);
    testing::news(
        &mut online,
        [WorldEvent::Entered {
            capabilities: vec![Capability::Talking],
            choices: Vec::new(),
            session_id: 5,
            zone: "qeytoqrg".into(),
            player: Box::new(testing::player(7)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }],
    );
    testing::connect(&mut online, true);
    let spawn = |spawn_id, name: &str, kind| SpawnState {
        name: name.into(),
        kind,
        pet_owner: None,
        ..testing::pet(spawn_id, 7)
    };
    testing::news(
        &mut online,
        [WorldEvent::Spawns(vec![
            spawn(8, name, SpawnKind::Player),
            spawn(9, "a_guard00", SpawnKind::Npc),
            spawn(10, "Someone", SpawnKind::PlayerCorpse),
            testing::pet(11, 7),
        ])],
    );
    online
}

#[test]
fn a_social_line_sends_ttell_as_the_tell_a_typed_one_is() {
    let mut online = with_others("Friend");
    let (queue, received) = std::sync::mpsc::sync_channel(4);
    let outbox = crate::outbox::Outbox::new(Some(queue));
    let qol = Settings::default();
    let mut chat = ChatState::default();
    let mut asks = Asks::default();
    // With no target, the Titanium program says and sends nothing.
    assert_eq!(
        commands::testing::typed("/tt hi", (&mut chat, &mut asks), &mut online, &outbox, &qol),
        Ok(())
    );
    assert!(received.try_recv().is_err());
    assert!(asks.waiting::<crate::targeted::Refusal>().is_none());
    // An NPC's name has a `_`: the program's refusal line is queued.
    online.select_target(Some(9));
    commands::testing::typed("/tt hi", (&mut chat, &mut asks), &mut online, &outbox, &qol).unwrap();
    assert!(received.try_recv().is_err());
    assert_eq!(
        asks.take::<crate::targeted::Refusal>(),
        Some(super::super::targeted::Refusal::Refused)
    );
    online.select_target(Some(8));
    commands::testing::typed(
        "/tt hi there",
        (&mut chat, &mut asks),
        &mut online,
        &outbox,
        &qol,
    )
    .unwrap();
    let typed = |received: &std::sync::mpsc::Receiver<ClientCommand>| {
        received.try_recv().map(|command| match command {
            ClientCommand::Chat(Stamped {
                command: ChatCommand::InAdmission { message, .. },
                ..
            }) => ClientCommand::SendChat(message),
            other => other,
        })
    };
    let sent = typed(&received).unwrap();
    commands::testing::typed(
        "/tell Friend hi there",
        (&mut chat, &mut asks),
        &mut online,
        &outbox,
        &qol,
    )
    .unwrap();
    assert_eq!(sent, typed(&received).unwrap());
    assert_eq!(
        sent,
        ClientCommand::SendChat(OutboundChat::Tell {
            recipient: "Friend".into(),
            message: "hi there".into(),
        })
    );
    assert!(received.try_recv().is_err());
    // /whotarget lists the zone locally, as a typed `/who Friend` does,
    // and sends nothing.
    commands::testing::typed(
        "/whotarget",
        (&mut chat, &mut asks),
        &mut online,
        &outbox,
        &qol,
    )
    .unwrap();
    assert_eq!(
        asks.take::<crate::who::Zone>().map(|asked| asked.0),
        zone_who("/who Friend")
    );
    assert!(received.try_recv().is_err());
}

#[test]
fn ordinary_social_slash_commands_use_the_admissions_capabilities() {
    use super::super::online::{OnlineState, testing};
    use eq_client_core::Capability;

    let mut online = OnlineState::new(true);
    let (queue, received) = std::sync::mpsc::sync_channel(1);
    let outbox = crate::outbox::Outbox::new(Some(queue));
    let qol = Settings::default();
    let lines = [
        "/assist",
        "/random 20 10",
        "/emote waves.",
        "/afk",
        "/anon",
        "/roleplay",
    ];
    let admit = |online: &mut OnlineState, session_id, capabilities| {
        testing::news(
            online,
            [eq_client_core::WorldEvent::Entered {
                capabilities,
                choices: Vec::new(),
                session_id,
                zone: "qeytoqrg".into(),
                player: Box::new(testing::player(7)),
                far_clip: None,
                server: eq_client_core::server_rules::Server::EqEmu,
                zone_id: 0,
            }],
        );
        testing::connect(online, true);
        online.select_target(Some(8));
    };
    admit(&mut online, 4, Vec::new());
    for line in lines {
        assert!(commands::testing::game(line, &mut online, &outbox, &qol).is_err());
        assert!(received.try_recv().is_err());
    }

    admit(
        &mut online,
        5,
        vec![
            Capability::Assisting,
            Capability::Rolling,
            Capability::Emoting,
            Capability::Listing,
        ],
    );
    // A stamp's time is the moment of the line, so the admission and
    // what was asked are compared.
    let mut lines = lines.into_iter();
    for expected in [
        SocialCommand::Assist { spawn_id: 8 },
        SocialCommand::Random { low: 20, high: 10 },
        SocialCommand::Emote {
            text: "waves.".into(),
        },
    ] {
        commands::testing::game(lines.next().unwrap(), &mut online, &outbox, &qol).unwrap();
        let ClientCommand::Social(Stamped { stamp, command }) = received.try_recv().unwrap() else {
            panic!("expected a social command: {expected:?}");
        };
        assert_eq!((stamp.session_id, command), (5, expected));
    }
    for expected in [
        ListingCommand::ToggleAway,
        ListingCommand::ToggleAnonymous,
        ListingCommand::ToggleRoleplay,
    ] {
        commands::testing::game(lines.next().unwrap(), &mut online, &outbox, &qol).unwrap();
        let ClientCommand::Listing(Stamped { stamp, command }) = received.try_recv().unwrap()
        else {
            panic!("expected a listing command: {expected:?}");
        };
        assert_eq!((stamp.session_id, command), (5, expected));
    }
    assert!(lines.next().is_none());
}

#[test]
fn sheathe_aggressive_and_rewind_go_only_where_the_server_takes_them() {
    use super::super::online::{OnlineState, testing};
    use eq_client_core::Capability;
    use eq_network_game::appearance::Stance;

    let mut online = OnlineState::new(true);
    let (queue, received) = std::sync::mpsc::sync_channel(1);
    let outbox = crate::outbox::Outbox::new(Some(queue));
    let qol = Settings::default();
    let admit = |online: &mut OnlineState, session_id, capabilities| {
        testing::news(
            online,
            [eq_client_core::WorldEvent::Entered {
                capabilities,
                choices: Vec::new(),
                session_id,
                zone: "qeytoqrg".into(),
                player: Box::new(testing::player(7)),
                far_clip: None,
                server: eq_client_core::server_rules::Server::EqEmu,
                zone_id: 0,
            }],
        );
        testing::connect(online, true);
    };
    admit(&mut online, 4, Vec::new());
    for line in ["/sheathe", "/aggressive"] {
        assert!(commands::testing::game(line, &mut online, &outbox, &qol).is_err());
        assert!(received.try_recv().is_err());
    }

    assert!(commands::testing::game("/rewind", &mut online, &outbox, &qol).is_err());
    assert!(received.try_recv().is_err());

    admit(
        &mut online,
        5,
        vec![Capability::WeaponStances, Capability::Rewinding],
    );
    commands::testing::game("/rewind", &mut online, &outbox, &qol).unwrap();
    let ClientCommand::Social(Stamped { stamp, command }) = received.try_recv().unwrap() else {
        panic!("expected /rewind's social command");
    };
    assert_eq!((stamp.session_id, command), (5, SocialCommand::Rewind));
    // Not offered: nothing goes and nothing is said.
    for line in ["/movelog", "/webupdate"] {
        commands::testing::game(line, &mut online, &outbox, &qol).unwrap();
        assert!(received.try_recv().is_err(), "{line}");
    }
    admit(&mut online, 6, vec![Capability::ServerReports]);
    for (line, sent) in [
        ("/movelog", SocialCommand::MoveLog),
        ("/WEBUPDATE", SocialCommand::WebUpdate),
    ] {
        commands::testing::game(line, &mut online, &outbox, &qol).unwrap();
        let ClientCommand::Social(Stamped { stamp, command }) = received.try_recv().unwrap() else {
            panic!("expected {line}'s social command");
        };
        assert_eq!((stamp.session_id, command), (6, sent), "{line}");
    }
    admit(
        &mut online,
        5,
        vec![Capability::WeaponStances, Capability::Rewinding],
    );
    for (line, stance) in [
        ("/sheathe", Stance::Sheathed),
        ("/AGGRESSIVE", Stance::Aggressive),
    ] {
        commands::testing::game(line, &mut online, &outbox, &qol).unwrap();
        let ClientCommand::Social(Stamped { stamp, command }) = received.try_recv().unwrap() else {
            panic!("expected a social command for {line}");
        };
        assert_eq!(
            (stamp.session_id, command),
            (5, SocialCommand::ToggleStance { stance })
        );
    }
}

#[test]
fn typed_departure_detaches_the_admission_before_login_input_or_exit() {
    use crate::login::{
        FrontEnd, Screen, Session,
        testing::{Fake, Heard, server},
    };
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{TryRecvError, sync_channel},
    };
    for (alias, closes) in [("/qu", false), ("/EXI", true)] {
        let heard = Arc::new(Mutex::new(Heard::default()));
        let stopped = Arc::new(AtomicBool::new(false));
        let (news, updates) = sync_channel(4);
        let (commands, queue) = sync_channel(4);
        let (front, updates, commands) = FrontEnd::launched(
            Box::new(Fake {
                servers: vec![server("Example", "remembered")],
                heard: heard.clone(),
            }),
            Some(Session {
                location_scope: None,
                spell_provider: eq_client_core::spell_tables::Binding::new(
                    eq_client_core::spell_tables::Policy::Installed,
                ),
                updates,
                commands,
                worker: Box::new(Stopping(stopped.clone())),
            }),
        );
        let mut online = crate::online::OnlineState::new(true);
        crate::online::testing::admit(&mut online, 4, crate::online::testing::player(12));
        online.camp_to(eq_client_core::camp::CampTo::Desktop);
        crate::online::testing::news(
            &mut online,
            [eq_client_core::WorldEvent::Camp(
                eq_client_core::CampStatus::LoggingOut,
            )],
        );
        assert_eq!(front.screen(&online), Screen::World);

        let mut app = crate::testing::app();
        app.insert_resource(front)
            .insert_resource(online)
            .insert_resource(crate::online::Updates(Mutex::new(updates)))
            .insert_resource(crate::outbox::Outbox::new(commands))
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<Assets<bevy::mesh::skinning::SkinnedMeshInverseBindposes>>()
            .add_message::<KeyboardInput>()
            .add_message::<AppExit>()
            .add_systems(
                Update,
                (
                    input,
                    crate::login::depart,
                    crate::login::form,
                    crate::online::leave,
                )
                    .chain(),
            );
        let old_scene = app.world_mut().spawn(crate::SceneEntity).id();
        app.world_mut()
            .resource_mut::<crate::options::OptionsState>()
            .options
            .qol
            .set(Fix::ExitAtOnce, !closes);
        enter_draft(&mut app, alias);

        let world = app.world();
        let online = world.resource::<crate::online::OnlineState>();
        let front = world.resource::<FrontEnd>();
        assert!(stopped.load(Ordering::SeqCst));
        assert!(!front.running());
        assert_eq!(front.screen(online), Screen::Login);
        assert_eq!(front.account, "remembered");
        assert_eq!(
            heard.lock().unwrap().connects,
            [] as [(usize, String, String); 0]
        );
        assert!(online.world().ended());
        assert_eq!(online.world().session_id(), None);
        assert!(online.world().player().is_none());
        assert!(online.world().camp_completion().is_none());
        assert!(world.get_entity(old_scene).is_err());
        assert!(world.resource::<crate::keys::Typing>().has(Holder::Login));
        assert!(!world.resource::<crate::keys::Typing>().composing);
        assert!(matches!(queue.try_recv(), Err(TryRecvError::Disconnected)));
        assert!(
            news.try_send(eq_client_core::WorldUpdate::Connection(
                eq_client_core::world::Link::Ended,
            ))
            .is_err()
        );
        assert_eq!(
            world.resource::<Messages<AppExit>>().len(),
            usize::from(closes)
        );
    }
}

#[test]
fn a_session_lost_in_the_world_returns_to_the_login_screen_with_its_reason() {
    use crate::login::{
        FrontEnd, Screen, Session,
        testing::{Fake, Heard, server},
    };
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::sync_channel,
    };
    let stopped = Arc::new(AtomicBool::new(false));
    let (_news, updates) = sync_channel(4);
    let (commands, _queue) = sync_channel(4);
    let (front, updates, commands) = FrontEnd::launched(
        Box::new(Fake {
            servers: vec![server("Example", "remembered")],
            heard: Arc::new(Mutex::new(Heard::default())),
        }),
        Some(Session {
            location_scope: None,
            spell_provider: eq_client_core::spell_tables::Binding::new(
                eq_client_core::spell_tables::Policy::Installed,
            ),
            updates,
            commands,
            worker: Box::new(Stopping(stopped.clone())),
        }),
    );
    let mut online = crate::online::OnlineState::new(true);
    crate::online::testing::admit(&mut online, 4, crate::online::testing::player(12));
    assert_eq!(front.screen(&online), Screen::World);

    let mut app = crate::testing::app();
    app.insert_resource(front)
        .insert_resource(online)
        .insert_resource(crate::online::Updates(Mutex::new(updates)))
        .insert_resource(crate::outbox::Outbox::new(commands))
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<StandardMaterial>>()
        .init_resource::<Assets<bevy::mesh::skinning::SkinnedMeshInverseBindposes>>()
        .add_message::<KeyboardInput>()
        .add_message::<AppExit>()
        .add_systems(Update, (crate::login::watch, crate::login::depart).chain());
    let old_scene = app.world_mut().spawn(crate::SceneEntity).id();
    app.update();
    // Nothing ended: the world stays.
    assert!(app.world().get_entity(old_scene).is_ok());
    assert!(!stopped.load(Ordering::SeqCst));

    // The server or the connection ends the session in the world.
    crate::online::testing::link(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        eq_client_core::world::Link::Ended,
    );
    app.update();

    let world = app.world();
    let online = world.resource::<crate::online::OnlineState>();
    let front = world.resource::<FrontEnd>();
    assert!(stopped.load(Ordering::SeqCst));
    assert!(!front.running());
    assert_eq!(front.screen(online), Screen::Login);
    // The reason stays on the login screen.
    assert_eq!(front.status, "The connection to the server ended");
    assert_eq!(online.world().session_id(), None);
    assert!(online.world().player().is_none());
    assert!(world.get_entity(old_scene).is_err());
    assert!(world.resource::<crate::keys::Typing>().has(Holder::Login));
    // Back at the login screen, not out of the game.
    assert_eq!(world.resource::<Messages<AppExit>>().len(), 0);
}

#[test]
fn camp_sits_first_and_game_commands_never_become_chat() {
    let mut online = super::super::online::OnlineState::new(true);
    let (queue, _received) = std::sync::mpsc::sync_channel(4);
    let outbox = crate::outbox::Outbox::new(Some(queue));
    assert!(
        crate::game_commands::game_commands("/say hello", &online, &outbox, &Settings::default())
            .is_none()
    );
    assert!(
        crate::game_commands::game_commands("hello", &online, &outbox, &Settings::default())
            .is_none()
    );
    assert!(
        crate::game_commands::game_commands("/camp", &online, &outbox, &Settings::default())
            .unwrap()
            .is_err()
    );
    crate::online::testing::admit(
        &mut online,
        4,
        eq_client_core::PlayerState {
            name: "Example".into(),
            titanium_environment: None,
            titanium_profile_type: None,
            titanium_profile_expansions: None,
            titanium_aa_game_master: None,
            base_attributes: None,
            deity: None,
            class: Some(2),
            spawn_id: 12,
            race: 1,
            gender: 0,
            level: 1,
            position: eq_client_core::WorldPosition::default(),
            mana: 0,
            endurance: None,
            skills: None,
            practice_points: None,
            languages: None,
            intoxication: None,
            disciplines: None,
            spell_refresh_ms: None,
            memorized_spells: [None; 8],
            size: 6.0,
            walk_speed: 0.0,
            run_speed: 0.0,
            hp_percent: Some(100),
            appearance: eq_client_core::outfit::Appearance::default(),
            listing: eq_client_core::listing::Listing::default(),
            name_parts: eq_client_core::names::NameParts::default(),
            posture: None,
        },
    );
    let commands =
        crate::game_commands::game_commands("/CAMP", &online, &outbox, &Settings::default())
            .unwrap()
            .unwrap();
    assert!(matches!(
        commands.as_slice(),
        [
            ClientCommand::Posture(Stamped {
                stamp: Stamp { session_id: 4, .. },
                command: PostureCommand::Set {
                    spawn_id: 12,
                    posture: eq_client_core::Posture::Sitting,
                    ..
                }
            }),
            ClientCommand::Leave(Stamped {
                stamp: Stamp { session_id: 4, .. },
                command: LeaveCommand::Camp
            })
        ]
    ));
    assert!(matches!(
        crate::game_commands::game_commands("/stand", &online, &outbox, &Settings::default())
            .unwrap()
            .unwrap()
            .as_slice(),
        [ClientCommand::Posture(Stamped {
            command: PostureCommand::Set {
                posture: eq_client_core::Posture::Standing,
                ..
            },
            ..
        })]
    ));
    // Words after a command that takes none make it chat.
    assert!(
        crate::game_commands::game_commands("/sit down", &online, &outbox, &Settings::default())
            .is_none()
    );
}

#[test]
fn camp_desktop_camps_as_camp_does_and_other_words_are_refused_not_chat() {
    use eq_client_core::camp::CampTo;
    let mut online = super::super::online::OnlineState::new(true);
    let (queue, received) = std::sync::mpsc::sync_channel(8);
    let outbox = crate::outbox::Outbox::new(Some(queue));
    crate::online::testing::admit(&mut online, 4, crate::online::testing::player(12));
    for typed in ["/camp desktop", "/CAMP Desktop"] {
        assert!(matches!(
            crate::game_commands::game_commands(typed, &online, &outbox, &Settings::default())
                .unwrap()
                .unwrap()
                .as_slice(),
            [
                ClientCommand::Posture(Stamped {
                    command: PostureCommand::Set {
                        posture: eq_client_core::Posture::Sitting,
                        ..
                    },
                    ..
                }),
                ClientCommand::Leave(Stamped {
                    stamp: Stamp { session_id: 4, .. },
                    command: LeaveCommand::Camp
                })
            ]
        ));
        assert_eq!(
            crate::game_commands::camp_destination(typed),
            Some(CampTo::Desktop)
        );
    }
    assert_eq!(
        crate::game_commands::camp_destination("/camp"),
        Some(CampTo::CharacterSelect)
    );
    assert_eq!(
        crate::game_commands::camp_destination("/camping desktop"),
        None
    );
    // Another word is refused in the client's words, never sent as chat.
    let refusal =
        crate::game_commands::game_commands("/camp server", &online, &outbox, &Settings::default())
            .unwrap()
            .unwrap_err();
    assert!(refusal.contains("/camp desktop"), "{refusal}");
    assert_eq!(crate::game_commands::camp_destination("/camp server"), None);

    // Typed, the camp it asks for ends on the desktop once the session
    // says it began; nothing is sent for the refused word.
    let mut state = ChatState::default();
    let mut typing = crate::keys::Typing::default();
    state.draft.replace("/camp server");
    submit(&mut state, &mut typing, &mut online, &outbox);
    assert!(received.try_recv().is_err());
    state.draft.replace("/camp desktop");
    submit(&mut state, &mut typing, &mut online, &outbox);
    assert!(matches!(
        received.try_recv(),
        Ok(ClientCommand::Posture(Stamped {
            command: PostureCommand::Set { .. },
            ..
        }))
    ));
    assert!(matches!(
        received.try_recv(),
        Ok(ClientCommand::Leave(Stamped {
            command: LeaveCommand::Camp,
            ..
        }))
    ));
    online.tell(
        &eq_client_core::WorldUpdate::Game(eq_client_core::WorldEvent::Camp(
            eq_client_core::CampStatus::Preparing,
        )),
        std::time::Instant::now(),
        &eq_client_core::world::NoSpells,
    );
    assert_eq!(
        online.world().camp().map(|camp| camp.to),
        Some(CampTo::Desktop)
    );
}

#[test]
fn keep_camping_when_hit_selects_a_timed_camp_only_where_offered() {
    use crate::online::testing;
    use eq_client_core::Capability;

    let mut settings = Settings::default();
    settings.set(Fix::KeepCampingWhenHit, true);
    for (capabilities, expected) in [
        (Capability::ALL.to_vec(), LeaveCommand::CampKeepingSeat),
        (vec![Capability::Camping], LeaveCommand::Camp),
    ] {
        let mut online = super::super::online::OnlineState::new(true);
        testing::enter_with(&mut online, 4, testing::player(12), None, capabilities);
        let (queue, _received) = std::sync::mpsc::sync_channel(2);
        let outbox = crate::outbox::Outbox::new(Some(queue));
        for input in ["/camp", "/camp desktop"] {
            let commands = crate::game_commands::game_commands(input, &online, &outbox, &settings)
                .unwrap()
                .unwrap();
            assert!(matches!(
                commands.as_slice(),
                [
                    ClientCommand::Posture(Stamped {
                        command: PostureCommand::Set { posture: eq_client_core::Posture::Sitting, .. },
                        ..
                    }),
                    ClientCommand::Leave(Stamped { command, .. }),
                ] if command == &expected
            ));
        }
    }
}

#[test]
fn immediate_camp_sends_one_logout_intent_and_waits_for_the_session() {
    use eq_client_core::camp::CampTo;
    let mut online = super::super::online::OnlineState::new(true);
    let (queue, received) = std::sync::mpsc::sync_channel(8);
    let outbox = crate::outbox::Outbox::new(Some(queue));
    crate::online::testing::admit(&mut online, 4, crate::online::testing::player(12));
    let mut qol = Settings::default();
    qol.set(Fix::ExitAtOnce, true);
    qol.set(Fix::KeepCampingWhenHit, true);
    for typed in ["/camp", "/CAMP Desktop"] {
        assert!(matches!(
            crate::game_commands::game_commands(typed, &online, &outbox, &qol)
                .unwrap()
                .unwrap()
                .as_slice(),
            [ClientCommand::Leave(Stamped {
                stamp: Stamp { session_id: 4, .. },
                command: LeaveCommand::AtOnce
            })]
        ));
    }
    assert!(
        crate::game_commands::game_commands("/camp server", &online, &outbox, &qol)
            .unwrap()
            .is_err()
    );
    assert!(received.try_recv().is_err());

    // Buttons and script slash steps share this submission path. The
    // destination is remembered, but neither queueing nor LoggingOut is a
    // server acknowledgement that the character left.
    commands::testing::game("/camp desktop", &mut online, &outbox, &qol).unwrap();
    assert!(matches!(
        received.try_recv(),
        Ok(ClientCommand::Leave(Stamped {
            stamp: Stamp { session_id: 4, .. },
            command: LeaveCommand::AtOnce
        }))
    ));
    assert!(received.try_recv().is_err());
    assert!(online.world().connected() && !online.world().leaving());
    crate::online::testing::news(
        &mut online,
        [eq_client_core::WorldEvent::Camp(
            eq_client_core::CampStatus::LoggingOut,
        )],
    );
    assert_eq!(
        online.world().camp().map(|camp| camp.to),
        Some(CampTo::Desktop)
    );
    assert!(!online.world().leaving());
    crate::online::testing::news(
        &mut online,
        [eq_client_core::WorldEvent::Camp(
            eq_client_core::CampStatus::Camped,
        )],
    );
    assert!(online.world().leaving());
}

#[test]
fn immediate_camp_still_refuses_dead_disconnected_or_unoffered_requests() {
    let mut online = super::super::online::OnlineState::new(true);
    let (queue, received) = std::sync::mpsc::sync_channel(8);
    let outbox = crate::outbox::Outbox::new(Some(queue));
    let mut qol = Settings::default();
    qol.set(Fix::ExitAtOnce, true);
    assert!(commands::testing::game("/camp", &mut online, &outbox, &qol).is_err());
    crate::online::testing::news(
        &mut online,
        [eq_client_core::WorldEvent::Entered {
            capabilities: Vec::new(),
            choices: Vec::new(),
            session_id: 3,
            zone: "qeytoqrg".into(),
            player: Box::new(crate::online::testing::player(12)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }],
    );
    crate::online::testing::connect(&mut online, true);
    assert!(commands::testing::game("/camp", &mut online, &outbox, &qol).is_err());
    crate::online::testing::admit(&mut online, 4, crate::online::testing::player(12));
    crate::online::testing::connect(&mut online, false);
    assert!(commands::testing::game("/camp", &mut online, &outbox, &qol).is_err());
    crate::online::testing::connect(&mut online, true);
    crate::online::testing::news(
        &mut online,
        [eq_client_core::WorldEvent::Death(eq_client_core::Death {
            spawn_id: 12,
            killer_id: 0,
            corpse_id: 0,
            bind_zone_id: 0,
            corpse_name: None,
        })],
    );
    assert!(commands::testing::game("/camp", &mut online, &outbox, &qol).is_err());
    assert!(received.try_recv().is_err());
}

#[test]
fn who_consent_corpse_and_pet_commands_reach_the_game() {
    let mut online = super::super::online::OnlineState::new(true);
    let (queue, _received) = std::sync::mpsc::sync_channel(4);
    let outbox = crate::outbox::Outbox::new(Some(queue));
    crate::online::testing::admit(&mut online, 4, crate::online::testing::player(12));
    assert!(matches!(
        crate::game_commands::game_commands(
            "/who all wiz 50 60",
            &online,
            &outbox,
            &Settings::default()
        )
        .unwrap()
        .unwrap()
        .as_slice(),
        [ClientCommand::Who(Stamped {
            stamp: Stamp { session_id: 4, .. },
            command: WhoCommand::All {
                filter: eq_client_core::who::WhoFilter {
                    class: Some(12),
                    levels: Some((50, 60)),
                    ..
                }
            }
        })]
    ));
    assert!(
        crate::game_commands::game_commands("/who", &online, &outbox, &Settings::default())
            .unwrap()
            .is_err()
    );
    // Consent names a player; the corpse commands want a corpse targeted,
    // but a drop without one drops them all.
    assert!(matches!(
        crate::game_commands::game_commands("/consent Helper", &online, &outbox, &Settings::default())
            .unwrap()
            .unwrap()
            .as_slice(),
        [ClientCommand::Corpse(Stamped { stamp: Stamp { session_id: 4, .. }, command: CorpseCommand::Consent { name, given: true } })] if name == "Helper"
    ));
    assert!(matches!(
        crate::game_commands::game_commands("/deny Helper", &online, &outbox, &Settings::default())
            .unwrap()
            .unwrap()
            .as_slice(),
        [ClientCommand::Corpse(Stamped {
            command: CorpseCommand::Consent { given: false, .. },
            ..
        })]
    ));
    assert_eq!(
        crate::game_commands::game_commands("/corpsedrag", &online, &outbox, &Settings::default())
            .unwrap(),
        Err("You must first target a corpse.".into())
    );
    // A pet command aims at the target; a word that names no order
    // sends nothing and says nothing, as the program's sender (0x49975b).
    assert!(matches!(
        crate::game_commands::game_commands(
            "/pet back off",
            &online,
            &outbox,
            &Settings::default()
        )
        .unwrap()
        .unwrap()
        .as_slice(),
        [ClientCommand::Pet(Stamped {
            command: PetRequest::Order {
                command: eq_client_core::pets::PetCommand::BackOff,
                ..
            },
            ..
        })]
    ));
    for silent in ["/pet dance", "/pet"] {
        assert_eq!(
            crate::game_commands::game_commands(silent, &online, &outbox, &Settings::default())
                .unwrap(),
            Ok(Vec::new())
        );
    }
    assert!(matches!(
        crate::game_commands::game_commands("/corpsedrop", &online, &outbox, &Settings::default())
            .unwrap()
            .unwrap()
            .as_slice(),
        [ClientCommand::Corpse(Stamped {
            command: CorpseCommand::Drop { spawn_id: None, .. },
            ..
        })]
    ));
}
#[test]
fn sending_a_line_or_an_empty_enter_returns_the_keyboard_to_the_game() {
    let (sender, receiver) = std::sync::mpsc::sync_channel(4);
    let mut online = super::super::online::OnlineState::new(true);
    crate::online::testing::admit(&mut online, 1, crate::online::testing::player(1));
    let mut app = App::new();
    crate::keys::testing::install(&mut app);
    app.init_resource::<ChatState>()
        .init_resource::<Asks>()
        .insert_resource(crate::slash_commands::all())
        .init_resource::<super::super::windows::pointer::Wheel>()
        .add_message::<KeyboardInput>()
        .insert_resource(online)
        .insert_resource(crate::outbox::Outbox::new(Some(sender)))
        .init_resource::<ButtonInput<MouseButton>>()
        .add_systems(Update, input);
    let enter = KeyboardInput {
        key_code: KeyCode::Enter,
        logical_key: Key::Enter,
        state: bevy::input::ButtonState::Pressed,
        text: None,
        repeat: false,
        window: Entity::PLACEHOLDER,
    };
    {
        let mut state = app.world_mut().resource_mut::<ChatState>();
        state.draft.replace("hello");
        state.views.entry(ChatTab::All).or_default().follow = false;
    }
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .composing = true;
    app.world_mut().write_message(enter.clone());
    app.update();
    assert!(receiver.try_recv().is_ok());
    assert!(!app.world().resource::<crate::keys::Typing>().composing);
    assert_eq!(app.world().resource::<ChatState>().draft.text(), "");
    // A line sent brings the chat back to its newest line.
    assert!(app.world().resource::<ChatState>().views[&ChatTab::All].follow);
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .composing = true;
    app.world_mut().write_message(enter);
    app.update();
    assert!(!app.world().resource::<crate::keys::Typing>().composing);
    assert!(receiver.try_recv().is_err());
}

#[test]
fn a_received_link_survives_prefix_edits_and_uses_the_normal_tell_path() {
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let outbox = crate::outbox::Outbox::new(Some(tx));
    let mut online = crate::online::OnlineState::new(true);
    crate::online::testing::admit(&mut online, 1, crate::online::testing::player(1));
    let mut chat = ChatState::default();
    let mut received = system_line("Synthetic blade");
    received.source = Source::Server;
    let body = format!("00002A{:031X}1234ABCD", 0);
    let link = ItemLink {
        body: body.clone(),
        text: "Synthetic blade".into(),
        item_id: 42,
        start: 0,
        end: 0,
        text_start: 0,
        text_end: "Synthetic blade".len(),
    };
    received.message.item_links.push(link.clone());
    chat.receive(received, &online);
    let arrival = chat.history.revision();
    chat.compose_clicked_link((arrival, 0), &online).unwrap();
    chat.draft.home();
    chat.draft.insert_text("/tell Friend See ");
    chat.draft.end();
    chat.draft.insert_text(" please");
    let mut typing = crate::keys::Typing::composing();
    submit(&mut chat, &mut typing, &mut online, &outbox);
    assert_eq!(
        rx.try_recv().unwrap(),
        ClientCommand::SendChat(OutboundChat::Tell {
            recipient: "Friend".into(),
            message: format!("See \x12{body}Synthetic blade\x12 please"),
        })
    );
    assert_eq!(chat.draft.text(), "");
    assert!(!typing.composing);

    chat.compose_clicked_link((arrival, 0), &online).unwrap();
    chat.clear_link_scope();
    assert_eq!(chat.draft.text(), "Synthetic blade");
    assert!(!chat.draft.has_links());
    assert!(chat.compose_clicked_link((arrival, 0), &online).is_err());
}

#[test]
fn retained_links_outlive_the_script_index_and_follow_the_same_profile() {
    use crate::online::testing;
    let mut online = OnlineState::new(true);
    let mut player = testing::player(1);
    player.name = "Example".into();
    testing::news(
        &mut online,
        [eq_client_core::WorldEvent::WorldName {
            short_name: "synthetic".into(),
        }],
    );
    testing::admit(&mut online, 1, player.clone());
    let mut chat = ChatState::default();
    let received = |id, channel| {
        let mut line = system_line("Blade");
        line.channel = channel;
        line.source = Source::Server;
        line.message.item_links.push(ItemLink {
            body: format!("0{id:05X}{:031X}1234ABCD", 0),
            text: "Blade".into(),
            item_id: id,
            start: 0,
            end: 0,
            text_start: 0,
            text_end: 5,
        });
        line
    };
    chat.receive(received(42, ChannelName::Guild), &online);
    let first = chat.history.revision();
    for id in 43..59 {
        chat.receive(received(id, ChannelName::Auction), &online);
    }
    assert_eq!(chat.script_links(1).count(), SCRIPT_LINK_MESSAGES);
    assert!(chat.compose_link((1, first, 0), &online).is_err());
    assert!(chat.compose_clicked_link((first, 1), &online).is_err());
    chat.draft.insert_text("See ");
    chat.compose_clicked_link((first, 0), &online).unwrap();
    let wire = chat.draft.encoded();

    let connection = online.connection_revision;
    testing::admit(&mut online, 2, player.clone());
    assert_eq!(online.connection_revision, connection);
    chat.admit_links(&online);
    assert_eq!(chat.draft.encoded(), wire);
    assert_eq!(chat.script_links(2).count(), 0);
    chat.compose_clicked_link((first, 0), &online).unwrap();
    for _ in 0..200 {
        chat.receive(received(42, ChannelName::Guild), &online);
    }
    assert!(chat.history.line(first).is_none());
    assert!(chat.compose_clicked_link((first, 0), &online).is_err());
    let duplicate = chat.history.revision();
    assert!(chat.compose_clicked_link((duplicate, 0), &online).is_ok());

    player.name = "Another".into();
    testing::admit(&mut online, 3, player);
    chat.admit_links(&online);
    assert_eq!(chat.draft.encoded(), "See BladeBladeBlade");
    assert!(chat.history.line(duplicate).is_some());
    assert!(chat.compose_clicked_link((duplicate, 0), &online).is_err());
}

#[test]
fn inventory_link_composition_uses_the_displayed_metadata_during_moves() {
    use crate::online::testing;
    use eq_client_core::inventory::{InventorySlot, InventoryUpdate};
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(1));
    let mut item = crate::preview::items()[0].clone();
    item.slot = InventorySlot(23);
    item.rules.titanium_link_hash = Some(0x1234_abcd);
    let mut unrelated = item.clone();
    unrelated.slot = InventorySlot(24);
    let mut chat = ChatState::default();
    testing::inventory(
        &mut online,
        InventoryUpdate::Snapshot(vec![item.clone(), unrelated.clone()]),
    );
    chat.compose_owned_link(item.slot, &online).unwrap();
    let original = chat.draft.encoded();

    unrelated.slot = InventorySlot(25);
    testing::inventory(
        &mut online,
        InventoryUpdate::Prediction(vec![item.clone(), unrelated.clone()]),
    );
    let before = online.world().inventory().clone();
    assert!(before.predicted());
    chat.draft.clear();
    chat.compose_owned_link(item.slot, &online).unwrap();
    assert_eq!(chat.draft.encoded(), original);
    assert_eq!(online.world().inventory(), &before);

    item.slot = InventorySlot::CURSOR;
    testing::inventory(
        &mut online,
        InventoryUpdate::Prediction(vec![item.clone(), unrelated]),
    );
    chat.draft.clear();
    chat.compose_owned_link(item.slot, &online).unwrap();
    assert_eq!(chat.draft.encoded(), original);
    testing::inventory(&mut online, InventoryUpdate::Remove(item.slot));
    assert!(chat.compose_owned_link(item.slot, &online).is_err());
    assert_eq!(chat.draft.encoded(), original);
}

#[test]
fn a_link_stays_available_while_the_same_bandage_slot_is_uncertain() {
    use crate::online::testing;
    use eq_client_core::inventory::{InventorySlot, InventoryUpdate};

    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(1));
    let slot = InventorySlot(23);
    let mut bandage = crate::preview::items()[0].clone();
    bandage.slot = slot;
    bandage.details.name = "Bandage".into();
    bandage.rules.item_type = eq_client_core::bind_wound::BANDAGE;
    bandage.rules.titanium_link_hash = Some(0x1234_abcd);
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![bandage]));
    let mut chat = ChatState::default();
    chat.compose_owned_link(slot, &online).unwrap();
    let original = chat.draft.encoded();

    testing::inventory(&mut online, InventoryUpdate::BandageStockPending(true));
    assert!(online.world().inventory().predicted());
    chat.draft.clear();
    chat.compose_owned_link(slot, &online).unwrap();
    assert_eq!(chat.draft.encoded(), original);

    testing::inventory(
        &mut online,
        InventoryUpdate::BandageStockUncertain(vec![slot]),
    );
    let inventory = online.world().inventory();
    assert!(!inventory.predicted());
    assert!(!inventory.custody_known(slot));
    chat.draft.clear();
    chat.compose_owned_link(slot, &online).unwrap();
    assert_eq!(chat.draft.encoded(), original);
}

#[test]
fn eqemu_link_expansion_checks_the_routed_body_and_retains_an_oversized_draft() {
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let outbox = crate::outbox::Outbox::new(Some(tx));
    let mut online = crate::online::OnlineState::new(true);
    crate::online::testing::admit(&mut online, 1, crate::online::testing::player(1));
    let mut chat = ChatState::default();
    chat.admit_links(&online);
    let label = "Blade!";
    let link = ItemLink {
        body: format!("00002A{:031X}1234ABCD", 0),
        text: label.into(),
        item_id: 42,
        start: 0,
        end: 0,
        text_start: 0,
        text_end: label.len(),
    };
    let dialect = online.world().generation();
    let mut typing = crate::keys::Typing::default();
    for suffix in ["x", "xy"] {
        chat.draft.replace("/tell Friend ");
        for index in 0..63 {
            if index != 0 {
                chat.draft.insert_text(" ");
            }
            chat.draft.insert_link(&link, dialect).unwrap();
        }
        chat.draft.insert_text(suffix);
        let before = chat.draft.text().to_owned();
        typing.composing = true;
        submit(&mut chat, &mut typing, &mut online, &outbox);
        if suffix == "x" {
            let ClientCommand::SendChat(OutboundChat::Tell { recipient, message }) =
                rx.try_recv().unwrap()
            else {
                panic!("expected a routed tell");
            };
            assert_eq!(recipient, "Friend");
            assert_eq!(message.len() + 11 * 63, 4095);
            assert_eq!(chat.draft.text(), "");
        } else {
            assert!(rx.try_recv().is_err());
            assert_eq!(chat.draft.text(), before);
            assert!(typing.composing);
            crate::online::testing::change_rules(&mut online, |rules| {
                rules.chat_link_growth.value = None;
            });
            submit(&mut chat, &mut typing, &mut online, &outbox);
            assert!(rx.try_recv().is_ok());
        }
    }
    chat.draft.replace(&format!("/tell {} ", "x".repeat(64)));
    chat.draft.insert_link(&link, dialect).unwrap();
    let before = chat.draft.text().to_owned();
    submit(&mut chat, &mut typing, &mut online, &outbox);
    assert!(rx.try_recv().is_err());
    assert_eq!(chat.draft.text(), before);
}

#[test]
fn a_complete_paste_chord_in_one_frame_never_types_v_or_submits() {
    let (mut app, receiver) = slash_app(true);
    app.world_mut()
        .resource_mut::<ChatState>()
        .draft
        .replace("kept");
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .composing = true;
    for (key, state) in [
        (Key::Control, bevy::input::ButtonState::Pressed),
        (
            Key::Character("v".into()),
            bevy::input::ButtonState::Pressed,
        ),
        (
            Key::Character("v".into()),
            bevy::input::ButtonState::Released,
        ),
        (Key::Control, bevy::input::ButtonState::Released),
    ] {
        app.world_mut().write_message(KeyboardInput {
            key_code: KeyCode::KeyV,
            text: Some("v".into()),
            logical_key: key,
            state,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
    }
    app.update();
    assert_eq!(app.world().resource::<ChatState>().draft.text(), "kept");
    assert!(receiver.try_recv().is_err());
}

#[test]
fn keys_typed_into_the_line_do_not_reach_the_game_as_it_closes() {
    let (sender, receiver) = std::sync::mpsc::sync_channel(4);
    let mut online = super::super::online::OnlineState::new(true);
    crate::online::testing::admit(&mut online, 1, crate::online::testing::player(1));
    let mut app = App::new();
    crate::keys::testing::install(&mut app);
    app.init_resource::<ChatState>()
        .init_resource::<Asks>()
        .insert_resource(crate::slash_commands::all())
        .init_resource::<super::super::windows::pointer::Wheel>()
        .add_message::<KeyboardInput>()
        .insert_resource(online)
        .insert_resource(crate::outbox::Outbox::new(Some(sender)))
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<ButtonInput<KeyCode>>()
        .add_systems(Update, (input, capture).chain());
    app.world_mut()
        .resource_mut::<ChatState>()
        .draft
        .replace("/say ");
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .composing = true;
    let key = |key_code, logical_key, text: Option<&str>, pressed, repeat| KeyboardInput {
        key_code,
        logical_key,
        state: if pressed {
            bevy::input::ButtonState::Pressed
        } else {
            bevy::input::ButtonState::Released
        },
        text: text.map(Into::into),
        repeat,
        window: Entity::PLACEHOLDER,
    };
    let nine = |pressed, repeat| {
        key(
            KeyCode::Digit9,
            Key::Character("9".into()),
            Some("9"),
            pressed,
            repeat,
        )
    };
    // The digit and Enter in one frame: the line takes both and closes.
    app.world_mut().write_message(nine(true, false));
    app.world_mut()
        .write_message(key(KeyCode::Enter, Key::Enter, None, true, false));
    {
        let mut physical = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        physical.press(KeyCode::Digit9);
        physical.press(KeyCode::Enter);
    }
    app.update();
    assert!(receiver.try_recv().is_ok());
    assert!(!app.world().resource::<crate::keys::Typing>().composing);
    let physical = app.world().resource::<ButtonInput<KeyCode>>();
    assert!(!physical.just_pressed(KeyCode::Digit9));
    assert!(!physical.just_pressed(KeyCode::Enter));
    // Its repeats stay the line's while it is held.
    app.world_mut().write_message(nine(true, true));
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Digit9);
    app.update();
    assert!(
        !app.world()
            .resource::<ButtonInput<KeyCode>>()
            .just_pressed(KeyCode::Digit9)
    );
    // Let go and pressed afresh, the key is the game's.
    app.world_mut().write_message(nine(false, false));
    app.world_mut().write_message(nine(true, false));
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Digit9);
    app.update();
    assert!(
        app.world()
            .resource::<ButtonInput<KeyCode>>()
            .just_pressed(KeyCode::Digit9)
    );
}

#[test]
fn a_mistake_is_said_in_the_chat_and_the_draft_stays() {
    let (sender, receiver) = std::sync::mpsc::sync_channel(4);
    let mut online = super::super::online::OnlineState::new(true);
    crate::online::testing::admit(&mut online, 1, crate::online::testing::player(1));
    let mut app = App::new();
    crate::keys::testing::install(&mut app);
    app.init_resource::<ChatState>()
        .init_resource::<Asks>()
        .insert_resource(crate::slash_commands::all())
        .init_resource::<super::super::windows::pointer::Wheel>()
        .add_message::<KeyboardInput>()
        .insert_resource(online)
        .insert_resource(crate::outbox::Outbox::new(Some(sender)))
        .init_resource::<ButtonInput<MouseButton>>()
        .add_systems(Update, input);
    app.world_mut()
        .resource_mut::<ChatState>()
        .draft
        .replace("/tell Friend");
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .composing = true;
    app.world_mut().write_message(KeyboardInput {
        key_code: KeyCode::Enter,
        logical_key: Key::Enter,
        state: bevy::input::ButtonState::Pressed,
        text: None,
        repeat: false,
        window: Entity::PLACEHOLDER,
    });
    app.update();
    assert!(receiver.try_recv().is_err());
    let state = app.world().resource::<ChatState>();
    assert_eq!(state.draft.text(), "/tell Friend");
    assert_eq!(
        state
            .history
            .lines(ChatTab::All)
            .last()
            .map(|(_, line)| (line.channel, line.message.text.as_str())),
        Some((ChannelName::System, "Use /tell Name message"))
    );
    assert!(app.world().resource::<crate::keys::Typing>().composing);
}

/// A chat app for the slash tests, admitted to the zone or not, with the
/// outbox's receiver.
fn slash_app(admitted: bool) -> (App, std::sync::mpsc::Receiver<ClientCommand>) {
    let (sender, receiver) = std::sync::mpsc::sync_channel(4);
    let mut online = super::super::online::OnlineState::new(true);
    if admitted {
        crate::online::testing::admit(&mut online, 1, crate::online::testing::player(1));
    }
    let mut app = App::new();
    crate::keys::testing::install(&mut app);
    app.init_resource::<ChatState>()
        .init_resource::<Asks>()
        .insert_resource(crate::slash_commands::all())
        .init_resource::<super::super::windows::pointer::Wheel>()
        .add_message::<KeyboardInput>()
        .insert_resource(online)
        .insert_resource(crate::outbox::Outbox::new(Some(sender)))
        .init_resource::<ButtonInput<MouseButton>>()
        .add_systems(Update, input);
    (app, receiver)
}

/// Sends a typed line with Enter, as the player does.
fn send_typed(app: &mut App, line: &str) {
    app.world_mut()
        .resource_mut::<ChatState>()
        .draft
        .replace(line);
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .composing = true;
    app.world_mut().write_message(KeyboardInput {
        key_code: KeyCode::Enter,
        logical_key: Key::Enter,
        state: bevy::input::ButtonState::Pressed,
        text: None,
        repeat: false,
        window: Entity::PLACEHOLDER,
    });
    app.update();
}

#[test]
fn typed_words_resolve_as_the_official_parser_resolves_them() {
    let (mut app, receiver) = slash_app(true);
    let sent = |receiver: &std::sync::mpsc::Receiver<ClientCommand>| {
        receiver.try_recv().ok().and_then(|command| match command {
            ClientCommand::SendChat(chat) => Some(chat),
            _ => None,
        })
    };
    send_typed(&mut app, "/m Friend hello");
    assert_eq!(
        sent(&receiver),
        Some(OutboundChat::Tell {
            recipient: "Friend".into(),
            message: "hello".into()
        })
    );
    send_typed(&mut app, "/rs ready");
    assert_eq!(sent(&receiver), Some(OutboundChat::Raid("ready".into())));
    send_typed(&mut app, "/guild hello");
    assert_eq!(sent(&receiver), Some(OutboundChat::Guild("hello".into())));
    send_typed(&mut app, "/g hi");
    assert_eq!(sent(&receiver), Some(OutboundChat::Group("hi".into())));
    // `/s` is `/split`, not `/say`.
    send_typed(&mut app, "/s 1");
    assert!(sent(&receiver).is_none());
    assert!(matches!(
        app.world_mut().resource_mut::<Asks>().take::<crate::sharing::Command>(),
        Some(super::super::sharing::Command::Split(coins)) if coins.platinum == 1
    ));
    // A game master's command for a player who isn't one, and a word
    // that is no command, send nothing and get the program's line
    // 0x305c (6.634); the line is spent.
    for line in ["/zone qeynos", "/group hi", "/b"] {
        send_typed(&mut app, line);
        assert!(receiver.try_recv().is_err(), "{line}");
        assert_eq!(
            app.world_mut()
                .resource_mut::<Asks>()
                .take_all::<crate::reports::ReportLine>(),
            [super::super::reports::ReportLine::new(
                crate::commands::UNKNOWN_LINE,
                crate::commands::UNKNOWN_COLOUR,
                crate::commands::UNKNOWN_WORDS,
            )],
            "{line}"
        );
        let chat = app.world().resource::<ChatState>();
        assert!(chat.draft.text().is_empty(), "{line}");
    }
    // `/raid` is the Raid window's, which leaves the words aside.
    send_typed(&mut app, "/raid hi");
    assert!(receiver.try_recv().is_err());
    let chat = app.world().resource::<ChatState>();
    assert_eq!(chat.draft.text(), "");
    assert_eq!(
        commands::testing::waiting(&app),
        Some(&crate::windows::Toggled(WindowId::Raid))
    );
}

#[test]
fn a_typed_line_sends_a_report_to_the_staff() {
    use eq_client_core::reports::BugCategory;
    let (mut app, receiver) = slash_app(true);
    let typed = Settings::default();
    send_typed(&mut app, "/petition  I am stuck in the wall. ");
    assert!(matches!(
        receiver.try_recv(),
        Ok(ClientCommand::Report(Stamped { stamp: Stamp { session_id: 1, .. }, command: ReportCommand::Petition { text, .. } }))
            if text == "I am stuck in the wall."
    ));
    assert_eq!(app.world().resource::<ChatState>().report_echo.len(), 1);
    // `/bug` is `/bugreport`, as the official parser resolves it.
    send_typed(&mut app, "/bug doors: it will not open");
    match receiver.try_recv() {
        Ok(ClientCommand::Report(Stamped {
            stamp: Stamp { session_id, .. },
            command: ReportCommand::Bug { report, .. },
        })) => {
            assert_eq!(session_id, 1);
            assert_eq!(report.category, BugCategory::DoorsAndPortals);
            assert_eq!(report.text, "it will not open");
            assert!(report.place.is_some());
        }
        other => panic!("{other:?}"),
    }
    // The petition and bug report each keep their own pending line.
    assert_eq!(app.world().resource::<ChatState>().report_echo.len(), 2);
    // Petition and guidehelp keep their existing empty-line responses.
    for line in ["/petition", "/guidehelp   "] {
        send_typed(&mut app, line);
        assert!(receiver.try_recv().is_err(), "{line}");
    }
    let queued: Vec<_> = app
        .world_mut()
        .resource_mut::<Asks>()
        .take_all::<crate::reports::ReportLine>()
        .iter()
        .map(|line| line.said(None).words.text)
        .collect();
    assert_eq!(
        queued,
        [
            "Use /petition with what to say.",
            "Use /guidehelp with what to say.",
        ]
    );

    // A social's line and a script's `slash` step run the typed line,
    // so each sends the same report; a button's game command does not.
    let mut chat = ChatState::default();
    let mut asks = Asks::default();
    let outbox = app
        .world_mut()
        .remove_resource::<crate::outbox::Outbox>()
        .unwrap();
    let mut online = app
        .world_mut()
        .remove_resource::<super::super::online::OnlineState>()
        .unwrap();
    for line in [
        "/petition I am stuck",
        "/bugreport the guard",
        "/feedback a note",
    ] {
        assert!(
            commands::testing::game(line, &mut online, &outbox, &Settings::default()).is_err(),
            "{line}"
        );
        assert!(receiver.try_recv().is_err(), "{line}");
        assert_eq!(
            commands::testing::typed(line, (&mut chat, &mut asks), &mut online, &outbox, &typed),
            Ok(()),
            "{line}"
        );
        assert!(
            matches!(receiver.try_recv(), Ok(ClientCommand::Report(_))),
            "{line}"
        );
    }
}

#[test]
fn typed_petition_view_delete_dispatch_in_order_without_local_queue_success() {
    let (mut app, receiver) = slash_app(true);
    for line in [
        "/petition Synthetic request.",
        "/viewpetition",
        "/deletepetition",
    ] {
        send_typed(&mut app, line);
    }
    let sent = receiver.try_iter().collect::<Vec<_>>();
    assert_eq!(sent.len(), 3);
    let mut kinds = Vec::new();
    for command in sent {
        let ClientCommand::Report(Stamped { stamp, command }) = command else {
            panic!("expected a normal report command");
        };
        assert_eq!(stamp.session_id, 1);
        kinds.push(command);
    }
    assert_eq!(
        kinds,
        [
            ReportCommand::Petition {
                text: "Synthetic request.".into()
            },
            ReportCommand::ViewPetition,
            ReportCommand::DeletePetition
        ]
    );
    assert_eq!(
        commands::testing::waiting::<crate::reports::ReportLine>(&app),
        None
    );
    assert_eq!(
        app.world()
            .resource::<ChatState>()
            .history
            .lines(ChatTab::All)
            .len(),
        0
    );
    // Fresh queue requests keep taking the ordinary route, without a UI timer.
    for line in [
        "/viewpetition",
        "/deletepetition",
        "/viewpetition",
        "/deletepetition",
    ] {
        send_typed(&mut app, line);
    }
    assert_eq!(receiver.try_iter().count(), 4);
}

#[test]
fn fixed_qol_typed_reports_ignore_legacy_false_and_use_the_normal_command_path() {
    use crate::report_windows::Report;
    use eq_client_core::{GameDialect, reports::BugCategory};
    for generation in [GameDialect::Titanium, GameDialect::EqMac, GameDialect::Rof2] {
        let (mut app, receiver) = slash_app(true);
        crate::online::testing::generation(
            &mut app
                .world_mut()
                .resource_mut::<super::super::online::OnlineState>(),
            generation,
        );
        let options = crate::options::OptionsState::new(&eq_client_core::options::Options::read(
            "typed_reports = false\nfree_chase_tilt = false\ninvert_y = true\n",
            eq_client_core::options::Options::default(),
        ));
        assert!(options.options.invert_y);
        app.insert_resource(options);
        for (line, report) in [
            ("/bug", Report::Bug),
            ("/bugreport  \t ", Report::Bug),
            ("/feedback", Report::Feedback),
            ("/feedback \t ", Report::Feedback),
        ] {
            send_typed(&mut app, line);
            assert!(receiver.try_recv().is_err(), "{generation:?}: {line}");
            assert_eq!(
                app.world_mut()
                    .resource_mut::<Asks>()
                    .take::<crate::report_windows::Open>()
                    .map(|asked| asked.0),
                Some(report)
            );
        }
        for (line, category, words) in [
            (
                "/bugreport pathing: blocked",
                BugCategory::Pathing,
                "blocked",
            ),
            ("/bugreport pathing:", BugCategory::Other, "pathing:"),
        ] {
            send_typed(&mut app, line);
            let ClientCommand::Report(Stamped {
                stamp: Stamp { session_id, .. },
                command: ReportCommand::Bug { report, .. },
            }) = receiver.try_recv().unwrap()
            else {
                panic!("expected bug report: {generation:?}: {line}");
            };
            assert_eq!(session_id, 1);
            assert_eq!(report.category, category);
            assert_eq!(report.text, words);
            assert!(report.place.is_some());
            assert!(
                app.world()
                    .resource::<Asks>()
                    .waiting::<crate::report_windows::Open>()
                    .is_none()
            );
        }
        send_typed(&mut app, "/feedback a note");
        assert!(
            matches!(receiver.try_recv(), Ok(ClientCommand::Report(Stamped { command: ReportCommand::Feedback { text, .. }, .. })) if text == "a note")
        );
        assert!(receiver.try_recv().is_err());
    }
}

#[test]
fn a_typed_report_the_session_does_not_offer_answers_as_today() {
    let (mut app, receiver) = slash_app(false);
    {
        let mut online = app
            .world_mut()
            .resource_mut::<super::super::online::OnlineState>();
        crate::online::testing::news(
            &mut online,
            [eq_client_core::WorldEvent::Entered {
                capabilities: eq_client_core::Capability::ALL
                    .iter()
                    .copied()
                    .filter(|capability| {
                        !matches!(
                            capability,
                            eq_client_core::Capability::Petitioning
                                | eq_client_core::Capability::ReportingBugs
                                | eq_client_core::Capability::SendingFeedback
                        )
                    })
                    .collect(),
                choices: Vec::new(),
                session_id: 1,
                zone: "qeytoqrg".into(),
                player: Box::new(crate::online::testing::player(1)),
                far_clip: None,
                server: eq_client_core::server_rules::Server::EqEmu,
                zone_id: 0,
            }],
        );
        crate::online::testing::connect(&mut online, true);
    }
    for name in ["petition", "bugreport", "feedback"] {
        send_typed(&mut app, &format!("/{name} a synthetic line"));
        assert!(receiver.try_recv().is_err(), "{name}");
        assert_eq!(
            app.world()
                .resource::<ChatState>()
                .history
                .lines(ChatTab::All)
                .last()
                .map(|(_, line)| line.message.text.as_str()),
            Some(format!("This client does not take /{name} that way yet.").as_str())
        );
    }
}

fn press_slash(app: &mut App) {
    press_slash_on(app, KeyCode::Slash);
}

fn press_slash_on(app: &mut App, key_code: KeyCode) {
    app.world_mut().write_message(KeyboardInput {
        key_code,
        logical_key: Key::Character("/".into()),
        state: bevy::input::ButtonState::Pressed,
        text: Some("/".into()),
        repeat: false,
        window: Entity::PLACEHOLDER,
    });
    app.update();
}

#[test]
fn a_slash_opens_the_line_with_itself_typed() {
    let (mut app, receiver) = slash_app(true);
    // A line left with Escape gives way to the slash.
    app.world_mut()
        .resource_mut::<ChatState>()
        .draft
        .replace("hello");
    press_slash(&mut app);
    assert!(app.world().resource::<crate::keys::Typing>().composing);
    assert_eq!(app.world().resource::<ChatState>().draft.text(), "/");
    assert!(receiver.try_recv().is_err());
    // In the line, a slash types as any character does.
    press_slash(&mut app);
    assert_eq!(app.world().resource::<ChatState>().draft.text(), "//");
}

#[test]
fn the_keypads_slash_opens_the_line_too() {
    let (mut app, _receiver) = slash_app(true);
    press_slash_on(&mut app, KeyCode::NumpadDivide);
    assert!(app.world().resource::<crate::keys::Typing>().composing);
    assert_eq!(app.world().resource::<ChatState>().draft.text(), "/");
}

#[test]
fn the_line_types_what_the_key_types() {
    let (mut app, _receiver) = slash_app(true);
    press_slash(&mut app);
    let key = |key_code, logical_key, text: &str| KeyboardInput {
        key_code,
        logical_key,
        state: bevy::input::ButtonState::Pressed,
        text: Some(text.into()),
        repeat: false,
        window: Entity::PLACEHOLDER,
    };
    for event in [
        // The window reports the space bar as a named key.
        key(KeyCode::KeyT, Key::Character("t".into()), "t"),
        key(KeyCode::Space, Key::Space, " "),
        // Shift's letter, as the window types it.
        key(KeyCode::KeyA, Key::Character("A".into()), "A"),
        key(KeyCode::NumpadDivide, Key::Character("/".into()), "/"),
        // Ctrl+A types only a control character, which is dropped.
        key(KeyCode::KeyA, Key::Character("a".into()), "\u{1}"),
    ] {
        app.world_mut().write_message(event);
    }
    app.update();
    assert_eq!(app.world().resource::<ChatState>().draft.text(), "/t A/");
}

#[test]
fn a_click_on_the_game_gives_the_keyboard_back_and_keeps_the_line() {
    let (mut app, receiver) = slash_app(true);
    let mut window = Window {
        focused: true,
        resolution: bevy::window::WindowResolution::new(800, 600),
        ..default()
    };
    window.set_physical_cursor_position(Some(bevy::math::DVec2::new(100.0, 100.0)));
    app.world_mut().spawn((window, PrimaryWindow));
    // The chat window: 300 by 200 at (24, 110).
    app.world_mut().spawn((
        Panel,
        super::super::windows::KeepsPress,
        ComputedNode {
            size: Vec2::new(300.0, 200.0),
            inverse_scale_factor: 1.0,
            ..default()
        },
        UiGlobalTransform::from(bevy::math::Affine2::from_translation(Vec2::new(
            174.0, 210.0,
        ))),
    ));
    press_slash(&mut app);
    let click = |app: &mut App, at: (f64, f64)| {
        app.world_mut()
            .query::<&mut Window>()
            .single_mut(app.world_mut())
            .unwrap()
            .set_physical_cursor_position(Some(bevy::math::DVec2::new(at.0, at.1)));
        let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        mouse.release(MouseButton::Left);
        mouse.clear();
        mouse.press(MouseButton::Left);
        app.update();
    };
    let composing = |app: &App| app.world().resource::<crate::keys::Typing>().composing;
    // A click in the chat window keeps the line open.
    click(&mut app, (100.0, 200.0));
    assert!(composing(&app));
    // A click on the game outside it closes the line, keeping its text.
    click(&mut app, (600.0, 500.0));
    assert!(!composing(&app));
    assert_eq!(app.world().resource::<ChatState>().draft.text(), "/");
    assert!(receiver.try_recv().is_err());
}

#[test]
fn a_slash_leaves_the_quantity_windows_number_and_character_select_alone() {
    let (mut app, _receiver) = slash_app(true);
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .set(Holder::Quantity, true);
    press_slash(&mut app);
    let typing = app.world().resource::<crate::keys::Typing>();
    assert!(typing.has(Holder::Quantity) && !typing.composing);
    assert_eq!(app.world().resource::<ChatState>().draft.text(), "");

    let (mut app, _receiver) = slash_app(false);
    press_slash(&mut app);
    assert!(!app.world().resource::<crate::keys::Typing>().composing);
    assert_eq!(app.world().resource::<ChatState>().draft.text(), "");
}

#[test]
fn the_chat_leaves_the_keys_to_the_quantity_windows_number() {
    let mut online = super::super::online::OnlineState::new(true);
    crate::online::testing::admit(&mut online, 1, crate::online::testing::player(1));
    let mut app = App::new();
    crate::keys::testing::install(&mut app);
    app.init_resource::<ChatState>()
        .init_resource::<Asks>()
        .insert_resource(crate::slash_commands::all())
        .init_resource::<super::super::windows::pointer::Wheel>()
        .add_message::<KeyboardInput>()
        .insert_resource(online)
        .insert_resource(crate::outbox::Outbox::new(None))
        .init_resource::<ButtonInput<MouseButton>>()
        .add_systems(Update, input);
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .set(Holder::Quantity, true);
    for (key_code, logical_key) in [
        (KeyCode::Digit5, Key::Character("5".into())),
        (KeyCode::Enter, Key::Enter),
    ] {
        app.world_mut().write_message(KeyboardInput {
            key_code,
            logical_key,
            state: bevy::input::ButtonState::Pressed,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
    }
    app.update();
    let typing = app.world().resource::<crate::keys::Typing>();
    assert!(typing.has(Holder::Quantity) && !typing.composing);
    assert_eq!(app.world().resource::<ChatState>().draft.text(), "");
}

#[test]
fn the_skinned_chat_takes_the_players_colour_for_a_kind_of_text() {
    let look = ChatLook {
        colors: [(256, [1, 2, 3]), (289, [4, 5, 6])].into(),
        font: None,
    };
    let line = |channel, message_type| ChatLine {
        channel,
        message_type,
        ..system_line("Synthetic line")
    };
    let client = |channel| {
        let [red, green, blue] = channel_rgb(channel);
        Color::srgb_u8(red, green, blue)
    };
    assert_eq!(
        look.color(&line(ChannelName::Say, None)),
        Color::srgb_u8(1, 2, 3)
    );
    // A kind the player set no colour for, and the system lines, which
    // are of many kinds, keep the client's.
    for channel in [ChannelName::Shout, ChannelName::System] {
        assert_eq!(look.color(&line(channel, None)), client(channel));
    }
    // A line the server gave a message type takes the player's colour
    // for that type, whatever its channel.
    assert_eq!(
        look.color(&line(ChannelName::System, Some(289))),
        Color::srgb_u8(4, 5, 6)
    );
    assert_eq!(
        look.color(&line(ChannelName::System, Some(15))),
        Color::srgb_u8(240, 240, 0),
    );
    assert_eq!(
        look.color(&line(ChannelName::Say, Some(290))),
        Color::srgb_u8(215, 154, 66)
    );
    // A type without a configurable or fixed color takes its channel's.
    let message_type = 42;
    assert_eq!(
        look.color(&line(ChannelName::Say, Some(message_type))),
        Color::srgb_u8(1, 2, 3)
    );
    assert_eq!(
        look.color(&line(ChannelName::System, Some(message_type))),
        client(ChannelName::System)
    );
}

#[test]
fn the_skinned_input_shows_only_the_line_and_the_caret() {
    let mut app = App::new();
    app.init_resource::<ChatState>()
        .init_resource::<Asks>()
        .insert_resource(crate::slash_commands::all())
        .init_resource::<crate::options::OptionsState>()
        .init_resource::<crate::keys::Typing>()
        .insert_resource(crate::online::OnlineState::new(false))
        .add_systems(Update, refresh);
    let bare = app
        .world_mut()
        .spawn((InputLabel, Bare, Text::new("x")))
        .id();
    let own = app.world_mut().spawn((InputLabel, Text::new("x"))).id();
    let text = |app: &App, entity| app.world().get::<Text>(entity).unwrap().0.clone();
    app.update();
    // Idle, the skin's box is empty; the client's own asks for Enter.
    assert_eq!(text(&app, bare), "");
    assert_eq!(text(&app, own), "Press Enter to chat");
    // Typing, the caret alone shows it.
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .composing = true;
    app.update();
    assert_eq!(text(&app, bare), "|");
}

#[test]
fn the_skins_boxes_hold_the_tabs_lines_and_input() {
    use bevy::ecs::system::RunSystemOnce;
    let mut app = App::new();
    app.init_resource::<crate::sheets::Sheets>()
        .init_resource::<Assets<Image>>()
        .init_resource::<crate::skin::UiSkin>()
        .insert_resource(crate::ViewerSettings(crate::ViewerConfig::default()))
        .init_resource::<ChatState>()
        .init_resource::<Asks>()
        .insert_resource(crate::slash_commands::all())
        .add_systems(Update, sync_tabs);
    app.world_mut()
        .run_system_once(|mut commands: Commands, mut art: crate::sheets::Art| {
            let tab_frame = eq_client_assets::sidl::FrameLook::default();
            commands.spawn(Node::default()).with_children(|window| {
                skinned_output(
                    window,
                    Node::default(),
                    (&mut art, Some(&tab_frame)),
                    WindowId::Chat,
                );
                skinned_input(window, Node::default(), WindowId::Chat);
            });
        })
        .unwrap();
    app.update();
    let world = app.world_mut();
    let count = |world: &mut World, filter: fn(EntityRef) -> bool| {
        world
            .iter_entities()
            .filter(|entity| filter(*entity))
            .count()
    };
    assert_eq!(
        count(world, |entity| entity.contains::<TabButton>()),
        ChatTab::ALL.len()
    );
    // Drawn in the skin, with none of the client's own look: its tabs in
    // the skin's tab frame, its input box bare, and an empty tab empty.
    assert_eq!(
        count(world, |entity| entity.contains::<TabButton>()
            && entity.contains::<Bare>()),
        ChatTab::ALL.len()
    );
    assert_eq!(
        count(world, |entity| entity.contains::<InputBox>()
            && entity.contains::<Bare>()),
        1
    );
    assert_eq!(
        count(world, |entity| entity
            .get::<Content>()
            .is_some_and(|content| content.bare)),
        1
    );
    for part in [
        |entity: EntityRef| entity.contains::<Viewport>(),
        |entity: EntityRef| entity.contains::<Content>(),
        |entity: EntityRef| entity.contains::<InputBox>(),
        |entity: EntityRef| entity.contains::<InputLabel>(),
    ] {
        assert_eq!(count(world, part), 1);
    }
    // Enter sends, as in the official client: the skin's window has no
    // Send button or footer.
    assert_eq!(count(world, |entity| entity.contains::<Send>()), 0);
    assert_eq!(count(world, |entity| entity.contains::<Latest>()), 0);
}

#[test]
fn character_selection_enter_does_not_open_chat_or_leak_after_admission() {
    let mut app = App::new();
    crate::keys::testing::install(&mut app);
    app.init_resource::<ChatState>()
        .init_resource::<Asks>()
        .insert_resource(crate::slash_commands::all())
        .init_resource::<super::super::windows::pointer::Wheel>()
        .add_message::<KeyboardInput>()
        .insert_resource(super::super::online::OnlineState::new(true))
        .insert_resource(crate::outbox::Outbox::new(None))
        .init_resource::<ButtonInput<MouseButton>>()
        .add_systems(Update, input);
    app.world_mut().write_message(KeyboardInput {
        key_code: KeyCode::Enter,
        logical_key: Key::Enter,
        state: bevy::input::ButtonState::Pressed,
        text: None,
        repeat: false,
        window: Entity::PLACEHOLDER,
    });
    app.update();
    assert!(!app.world().resource::<crate::keys::Typing>().composing);
    crate::online::testing::admit(
        &mut app
            .world_mut()
            .resource_mut::<super::super::online::OnlineState>(),
        1,
        crate::online::testing::player(1),
    );
    app.update();
    assert!(!app.world().resource::<crate::keys::Typing>().composing);
}

/// Every ask a session can leave pending, as the player or a script
/// makes them.
fn ask_everything(chat: &mut ChatState, asks: &mut Asks) {
    asks.ask_in(
        crate::target::Named("Example".into()),
        Some(crate::script::ExpectedWorld {
            admission_id: 1,
            zone: "samplezone".into(),
        }),
    );
    asks.ask(crate::who::Zone(zone_who("/who").unwrap()));
    asks.ask(super::super::whereabouts::Asked::Location);
    asks.ask(super::super::guild::Command::SetMotd("Hello".into()));
    asks.ask(super::super::sharing::Command::AutoSplit("on".into()));
    asks.ask(crate::piloting::Asked::Touched(8));
    asks.ask(crate::motion::Follow);
    asks.ask(super::super::tracking::TrackOption::Sort("d".into()));
    asks.ask(super::super::pet::PetTargeted::Found);
    asks.ask(crate::local_settings::Asked(
        super::super::local_settings::LocalSetting::ClearChat,
        ChatTab::All,
    ));
    chat.contacts.asked = Some(super::super::contacts::Asked::NoReply);
}

fn nothing_asked(chat: &ChatState, asks: &Asks) -> bool {
    asks.waiting::<crate::target::Named>().is_none()
        && asks.waiting::<crate::who::Zone>().is_none()
        && asks.waiting::<crate::whereabouts::Asked>().is_none()
        && asks.waiting::<crate::guild::Command>().is_none()
        && asks.waiting::<crate::sharing::Command>().is_none()
        && asks.waiting::<crate::piloting::Asked>().is_none()
        && asks.waiting::<crate::motion::Follow>().is_none()
        && asks.waiting::<crate::tracking::TrackOption>().is_none()
        && asks.waiting::<crate::pet::PetTargeted>().is_none()
        && asks.waiting::<crate::local_settings::Asked>().is_none()
        && chat.contacts.asked.is_none()
}

#[test]
fn a_session_that_ends_or_camps_leaves_no_ask_for_the_next() {
    use eq_client_core::{WorldEvent, WorldUpdate, world::Link};
    for end in [
        WorldUpdate::Connection(Link::Ended),
        WorldUpdate::Game(WorldEvent::Camp(eq_client_core::CampStatus::Camped)),
    ] {
        let (mut app, tx) = received_chat_app();
        let (queue, sent) = std::sync::mpsc::sync_channel(16);
        app.insert_resource(crate::outbox::Outbox::new(Some(queue)));
        app.world_mut()
            .resource_scope(|world, mut asks: Mut<Asks>| {
                ask_everything(&mut world.resource_mut::<ChatState>(), &mut asks);
            });
        let said = app.world().resource::<ChatState>().history.revision();
        tx.send(end.clone()).unwrap();
        app.update();
        let chat = app.world().resource::<ChatState>();
        assert!(
            nothing_asked(chat, app.world().resource::<Asks>()),
            "{end:?}"
        );
        // Nothing is said for them, and nothing goes out for them in the
        // next session.
        assert_eq!(chat.history.revision(), said, "{end:?}");
        crate::online::testing::admit(
            &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
            2,
            crate::online::testing::player(7),
        );
        app.update();
        assert!(nothing_asked(
            app.world().resource::<ChatState>(),
            app.world().resource::<Asks>()
        ));
        assert!(sent.try_recv().is_err(), "{end:?}");
    }
}

#[test]
fn a_zone_change_keeps_a_typed_ask_and_forgetting_clears_each_one() {
    // Within the session a typed ask survives a new admission, as before.
    let (mut app, _tx) = received_chat_app();
    commands::testing::ask(
        &mut app,
        super::super::guild::Command::SetMotd("Hello".into()),
    );
    crate::online::testing::admit(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        2,
        crate::online::testing::player(7),
    );
    app.update();
    assert!(
        app.world()
            .resource::<Asks>()
            .waiting::<crate::guild::Command>()
            .is_some()
    );
    // `/quit` to the login screen forgets through the same call.
    let mut chat = ChatState::default();
    let mut asks = Asks::default();
    ask_everything(&mut chat, &mut asks);
    chat.forget_admission();
    asks.forget(eq_client_state::asks::Moment::SessionEnded);
    assert!(nothing_asked(&chat, &asks));
}

fn received_chat_app() -> (App, std::sync::mpsc::Sender<eq_client_core::WorldUpdate>) {
    use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
    let (tx, rx) = std::sync::mpsc::channel();
    let mut app = crate::testing::app();
    let mut online = crate::online::OnlineState::new(true);
    crate::online::testing::admit(&mut online, 1, crate::online::testing::player(7));
    online.open_loot(9);
    app.add_message::<KeyboardInput>()
        .insert_resource(online)
        .insert_resource(crate::online::Updates(std::sync::Mutex::new(Some(rx))))
        .insert_resource(crate::hud::messages::Messages::parse(
            "EQST0002\n0 1\n12239 Synthetic assessment.\n12216 Synthetic standing.\n12227 Synthetic level.\n12072 Synthetic loot %1.\n60001 Synthetic typed system.\n",
        ))
        .insert_resource(ChatLook { colors: [(289, [4, 5, 6])].into(), font: None })
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<StandardMaterial>>()
        .init_resource::<Assets<SkinnedMeshInverseBindposes>>()
        .add_systems(Update, (crate::online::receive, input, refresh).chain());
    app.world_mut().spawn(Content {
        bare: true,
        ..default()
    });
    (app, tx)
}

#[test]
fn repeated_default_consider_key_responses_reach_history_and_render_as_distinct_lines() {
    use crate::real_clock::TestNow;
    use std::time::{Duration, Instant};
    let (mut app, _tx) = received_chat_app();
    app.insert_resource(crate::hud::messages::Messages::parse(
        "EQST0002\n0 0\n13063 synthetic command prompt\n12240 synthetic received prompt\n",
    ))
    .init_resource::<crate::options::OptionsState>()
    .add_systems(
        Update,
        (
            follow_options.before(crate::combat::input),
            crate::combat::input.after(input).before(refresh),
        ),
    );
    app.world_mut()
        .resource_mut::<crate::online::OnlineState>()
        .select_target(None);
    let start = Instant::now();
    for seconds in [0, 2, 4] {
        app.insert_resource(TestNow(start + Duration::from_secs(seconds)));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyC);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        app.update(); // A held key must not append another line.
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(KeyCode::KeyC);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
    }
    assert_eq!(shown(&mut app), vec!["synthetic command prompt"; 3]);
    let lines = app
        .world()
        .resource::<ChatState>()
        .history
        .lines(ChatTab::System);
    assert_eq!(lines.len(), 3);
    assert!(
        lines
            .iter()
            .all(|(_, line)| line.source == Source::Official)
    );
    assert!(lines.windows(2).all(|pair| pair[0].0 != pair[1].0));
}

#[test]
fn the_servers_answer_to_a_cast_short_of_mana_prints_as_it_comes_and_ends_the_hold() {
    use eq_client_core::{SpellUpdate, WorldEvent, WorldUpdate};
    // No cast is held back for mana here (read R49-34 g): the server
    // judges it. EQEmu answers with its string 199 and an interruption;
    // another server may answer in its own words after the cast began.
    let interrupted = WorldUpdate::Game(WorldEvent::Spell(SpellUpdate::Interrupted {
        caster_id: 7,
        message_id: 0x1b7,
        caster_name: None,
    }));
    let answered = WorldUpdate::Game(WorldEvent::CastAnswer(Admitted {
        session_id: 1,
        event: CastAnswer::Pending {
            spell_id: None,
            gem: None,
        },
    }));
    let answers = [
        (
            vec![
                WorldUpdate::ServerMessage {
                    string_id: 199,
                    arguments: Vec::new(),
                    message_type: Some(13),
                },
                interrupted.clone(),
                answered.clone(),
            ],
            "Synthetic short mana.",
        ),
        (
            vec![
                answered,
                WorldUpdate::Game(WorldEvent::Spell(SpellUpdate::Began {
                    caster_id: 7,
                    spell_id: 73,
                    duration_ms: 3000,
                })),
                WorldUpdate::Chat(system_line("Synthetic server words.")),
                interrupted,
            ],
            "Synthetic server words.",
        ),
    ];
    for (answer, words) in answers {
        let (mut app, tx) = received_chat_app();
        app.insert_resource(crate::hud::messages::Messages::parse(
            "EQST0002\n0 1\n199 Synthetic short mana.\n",
        ));
        tx.send(WorldUpdate::Game(WorldEvent::Mana(0))).unwrap();
        tx.send(WorldUpdate::Game(WorldEvent::CastAnswer(Admitted {
            session_id: 1,
            event: CastAnswer::Pending {
                spell_id: Some(73),
                gem: None,
            },
        })))
        .unwrap();
        app.update();
        let casting = |app: &App| {
            app.world()
                .resource::<crate::online::OnlineState>()
                .world()
                .casting()
                .holds_actions()
        };
        assert!(casting(&app));
        for update in answer {
            tx.send(update).unwrap();
        }
        app.update();
        assert!(!casting(&app), "{words}");
        assert!(shown(&mut app).iter().any(|line| line == words), "{words}");
    }
}

#[test]
fn consider_chat_uses_titaniums_fixed_palette() {
    for (kind, rgb) in [
        (2, [0, 128, 0]),
        (4, [0, 64, 255]),
        (6, [128, 128, 128]),
        (10, [224, 224, 224]),
        (13, [240, 0, 0]),
        (15, [240, 240, 0]),
        (18, [0, 240, 240]),
    ] {
        assert_eq!(consider_rgb(kind), Some(rgb));
    }
    assert_eq!(consider_rgb(20), None);
}

#[test]
fn classic_guard_consider_reaches_chat_with_the_level_color() {
    use eq_client_core::{
        WorldEvent, WorldUpdate,
        combat::{ConColor, Consideration},
    };
    let (mut app, tx) = received_chat_app();
    let guard = eq_client_core::SpawnState {
        body_type: None,
        name: "a_guard".into(),
        level: 20,
        pet_owner: None,
        ..crate::online::testing::pet(9, 7)
    };
    crate::online::testing::change_rules(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        |rules| rules.considers_by_level.value = true,
    );
    app.insert_resource(crate::hud::messages::Messages::parse(
        "EQST0002\n0 1\n12239 %1 %2 %3\n12220 synthetic standing\n12225 synthetic red.\n",
    ));
    let _ = app.world_mut().remove_resource::<ChatLook>();
    for event in [
        WorldEvent::Spawns(vec![guard]),
        WorldEvent::Consideration(Consideration {
            target_id: 9,
            faction: 9,
            color: ConColor::Other(77),
            hit_points: None,
        }),
    ] {
        tx.send(WorldUpdate::Game(event)).unwrap();
    }
    app.update();
    assert_eq!(
        shown(&mut app),
        ["A guard synthetic standing synthetic red."]
    );
    let line = column(&mut app)[0];
    assert_eq!(
        app.world().get::<TextColor>(line).unwrap().0,
        Color::srgb_u8(240, 0, 0),
    );
    let chat = app.world().resource::<ChatState>();
    assert_eq!(
        chat.history.lines(ChatTab::System)[0].1.message_type,
        Some(13),
    );
}

#[test]
fn received_item_link_identity_is_cleared_on_admission_change() {
    use eq_client_core::{WorldEvent, WorldUpdate};

    let (mut app, tx) = received_chat_app();
    let mut incoming = system_line("Synthetic blade");
    incoming.source = Source::Server;
    incoming.message.item_links.push(ItemLink {
        body: format!("00002A{}1234ABCD", "0".repeat(31)),
        text: "Synthetic blade".into(),
        item_id: 42,
        start: 0,
        end: 0,
        text_start: 0,
        text_end: 15,
    });
    tx.send(WorldUpdate::Chat(incoming)).unwrap();
    app.update();
    let chat = app.world().resource::<ChatState>();
    let (message, ordinal, link) = chat.script_links(1).next().unwrap();
    assert_eq!((ordinal, link.item_id), (0, 42));
    tx.send(WorldUpdate::Game(WorldEvent::Entered {
        capabilities: Vec::new(),
        choices: Vec::new(),
        session_id: 2,
        zone: "test".into(),
        player: Box::new(crate::online::testing::player(7)),
        far_clip: None,
        server: eq_client_core::server_rules::Server::EqEmu,
        zone_id: 0,
    }))
    .unwrap();
    app.update();
    let chat = app.world().resource::<ChatState>();
    assert!(chat.history.line(message).is_some());
    assert!(chat.script_links(1).next().is_none());
    assert!(chat.script_links(2).next().is_none());
}

#[test]
fn received_pet_responses_render_installed_nested_text_without_requiring_a_current_pet() {
    use eq_client_core::WorldUpdate;

    let (mut app, tx) = received_chat_app();
    app.insert_resource(crate::hud::messages::Messages::parse(
        "EQST0002\n0 0\n488 synthetic health %1\n554 %1 says '%T2'\n\
         1130 synthetic position\n1131 synthetic back off\n1132 synthetic follow\n\
         1134 synthetic guard\n5501 %1 attacks %2\n",
    ));
    assert!(
        app.world()
            .resource::<crate::online::OnlineState>()
            .world()
            .pet_intent()
            .is_none()
    );
    // A response can arrive after the pet is gone. Its received words and
    // category must survive independently of current ownership or selection.
    for (string_id, arguments) in [
        (488, vec!["57.25"]),
        (554, vec!["Synthetic pet", "1130"]),
        (554, vec!["Synthetic pet", "1131"]),
        (554, vec!["Synthetic pet", "1132"]),
        (554, vec!["Synthetic pet", "1134"]),
        (5501, vec!["Synthetic pet", "Synthetic target"]),
    ] {
        tx.send(WorldUpdate::ServerMessage {
            string_id,
            arguments: arguments.into_iter().map(Into::into).collect(),
            message_type: Some(337),
        })
        .unwrap();
    }
    app.update();
    let expected = [
        "synthetic health 57.25",
        "Synthetic pet says 'synthetic position'",
        "Synthetic pet says 'synthetic back off'",
        "Synthetic pet says 'synthetic follow'",
        "Synthetic pet says 'synthetic guard'",
        "Synthetic pet attacks Synthetic target",
    ];
    assert_eq!(shown(&mut app), expected);
    let history = &app.world().resource::<ChatState>().history;
    let system = history.lines(ChatTab::System);
    assert_eq!(system.len(), expected.len());
    assert!(system.iter().all(|(_, line)| {
        line.source == Source::Official && line.message_type == Some(337) && line.sender.is_none()
    }));
    for tab in [ChatTab::Tell, ChatTab::Say] {
        let ids = history
            .lines(tab)
            .into_iter()
            .map(|(id, _)| id)
            .collect::<Vec<_>>();
        assert_eq!(ids, Vec::<u64>::new());
    }
    app.update();
    assert_eq!(shown(&mut app), expected, "received replies do not replay");
}

#[test]
fn received_aa_purchase_names_use_database_ids_without_a_catalog_or_local_purchase() {
    use eq_client_core::WorldUpdate;
    let (mut app, tx) = received_chat_app();
    app.insert_resource(crate::hud::messages::Messages::parse_with_database(
        "EQST0002\n0 0\n410 gained %B1(1), cost %2 %T3\n411 improved %B1(1) rank %2, cost %3 %T4\n900 points\n",
        "12^1^Synthetic ability\n2^1^Another ability\n12^4^Not the title",
    ));
    for (string_id, arguments) in [
        (410, vec!["12", "1", "900"]),
        (411, vec!["2", "2", "1", "900"]),
        (410, vec!["999", "1", "900"]),
    ] {
        tx.send(WorldUpdate::ServerMessage {
            string_id,
            arguments: arguments.into_iter().map(Into::into).collect(),
            message_type: Some(15),
        })
        .unwrap();
    }
    app.update();
    let expected = [
        "gained Synthetic ability, cost 1 points",
        "improved Another ability rank 2, cost 1 points",
        "gained 999, cost 1 points",
    ];
    assert_eq!(shown(&mut app), expected);
    let history = &app.world().resource::<ChatState>().history;
    assert!(
        history
            .lines(ChatTab::System)
            .iter()
            .all(|(_, line)| line.source == Source::Official
                && line.message_type == Some(15)
                && line.sender.is_none())
    );
    app.update();
    assert_eq!(
        shown(&mut app),
        expected,
        "received purchase text does not replay"
    );
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "Keep the ordered receive and tab-switch rendering scenario together"
)]
fn received_consider_loot_and_system_lines_render_in_all_after_tab_switches() {
    use eq_client_core::{
        Coins, WorldEvent, WorldUpdate,
        combat::{ConColor, Consideration},
        loot::{LootResponse, LootUpdate},
    };
    let (mut app, tx) = received_chat_app();
    for update in [
        WorldUpdate::Chat(ChatLine {
            channel: ChannelName::Guild,
            source: Source::Server,
            sender: Some("Speaker".into()),
            ..system_line("Synthetic guild.")
        }),
        WorldUpdate::Game(WorldEvent::Consideration(Consideration {
            target_id: 9,
            faction: 5,
            color: ConColor::Blue,
            hit_points: None,
        })),
        WorldUpdate::Game(WorldEvent::Loot(LootUpdate::Opened {
            response: LootResponse::Normal,
            coins: Coins {
                gold: 1,
                ..Coins::default()
            },
        })),
        WorldUpdate::ServerMessage {
            string_id: 60_001,
            arguments: Vec::new(),
            message_type: Some(289),
        },
    ] {
        tx.send(update).unwrap();
    }
    app.update();
    let expected = [
        "Speaker (guild): Synthetic guild.",
        "Synthetic assessment.",
        "Synthetic loot 1 gold.",
        "Synthetic typed system.",
    ];
    assert_eq!(shown(&mut app), expected);
    let history = &app.world().resource::<ChatState>().history;
    assert_eq!(history.lines(ChatTab::System).len(), 3);
    assert!(
        history.lines(ChatTab::Say).is_empty(),
        "assessment and loot are not NPC/player speech"
    );
    assert!(
        history
            .lines(ChatTab::System)
            .iter()
            .all(|(_, line)| line.channel == ChannelName::System
                && line.source == Source::Official)
    );
    let button = app
        .world_mut()
        .spawn((
            TabButton(ChatTab::System, WindowId::Chat),
            Interaction::None,
        ))
        .id();
    crate::clicks::testing::click(&mut app, button);
    assert_eq!(shown(&mut app), expected[1..]);
    app.world_mut()
        .entity_mut(button)
        .insert(TabButton(ChatTab::Guild, WindowId::Chat));
    crate::clicks::testing::click(&mut app, button);
    assert_eq!(shown(&mut app), expected[..1]);
    // Receive another system line while a different filter is selected.
    tx.send(WorldUpdate::Chat(system_line("Synthetic local refusal.")))
        .unwrap();
    app.update();
    assert_eq!(shown(&mut app), expected[..1]);
    app.world_mut()
        .entity_mut(button)
        .insert(TabButton(ChatTab::All, WindowId::Chat));
    crate::clicks::testing::click(&mut app, button);
    let mut all = expected.to_vec();
    all.push("Synthetic local refusal.");
    assert_eq!(shown(&mut app), all);
    let typed = column(&mut app)
        .into_iter()
        .find(|entity| {
            app.world()
                .get::<Text>(*entity)
                .is_some_and(|text| text.0 == "Synthetic typed system.")
        })
        .unwrap();
    assert_eq!(
        app.world().get::<TextColor>(typed).unwrap().0,
        Color::srgb_u8(4, 5, 6)
    );
    let history = &app.world().resource::<ChatState>().history;
    let ids: Vec<_> = history
        .lines(ChatTab::All)
        .iter()
        .map(|(id, _)| *id)
        .collect();
    assert_eq!(ids, [1, 2, 3, 4, 5]);
    assert_eq!(history.lines(ChatTab::System).len(), 4);
    assert_eq!(
        history.lines(ChatTab::System).last().unwrap().1.source,
        Source::Client
    );
}

#[test]
fn pressing_tabs_filters_text_without_losing_history() {
    let mut app = App::new();
    crate::keys::testing::install(&mut app);
    app.init_resource::<ChatState>()
        .init_resource::<Asks>()
        .insert_resource(crate::slash_commands::all())
        .init_resource::<crate::options::OptionsState>()
        .init_resource::<super::super::windows::pointer::Wheel>()
        .add_message::<KeyboardInput>()
        .insert_resource(super::super::online::OnlineState::new(false))
        .insert_resource(crate::outbox::Outbox::new(None))
        .add_systems(Update, (input, refresh).chain());
    crate::clicks::testing::install(&mut app);
    app.world_mut().spawn(Content::default());
    let button = app
        .world_mut()
        .spawn((TabButton(ChatTab::Guild, WindowId::Chat), Interaction::None))
        .id();
    for line in crate::preview::chat_lines() {
        app.world_mut()
            .resource_mut::<ChatState>()
            .history
            .push(line);
    }
    crate::clicks::testing::click(&mut app, button);
    assert_eq!(
        app.world()
            .resource::<ChatState>()
            .groups
            .active(WindowId::Chat),
        Some(ChatTab::Guild)
    );
    // Each line reads in its log's words: without the installed table,
    // in this client's words for who spoke and where.
    let messages = shown(&mut app);
    assert_eq!(
        messages,
        ["Preview (guild): Meet by the tunnel when everyone is ready."]
    );
    app.world_mut()
        .entity_mut(button)
        .insert(TabButton(ChatTab::Auction, WindowId::Chat));
    crate::clicks::testing::click(&mut app, button);
    let messages = shown(&mut app);
    assert_eq!(
        messages,
        ["Preview (auction): WTS Fine Steel Long Sword - send a tell."]
    );
    // Its link is still the item's words.
    let mut links = app
        .world_mut()
        .query::<(&TextSpan, &super::super::items::ItemButton)>();
    let spans: Vec<_> = links
        .iter(app.world())
        .map(|(span, link)| (span.0.clone(), link.item_id()))
        .collect();
    assert_eq!(spans, [("Fine Steel Long Sword".to_owned(), 42)]);
    assert_eq!(
        app.world()
            .resource::<ChatState>()
            .history
            .lines(ChatTab::All)
            .len(),
        7
    );
}
#[test]
fn closing_a_detached_frame_returns_its_tabs_to_the_main_strip() {
    for via_escape in [false, true] {
        let mut app = crate::testing::app();
        app.add_systems(Startup, |mut commands: Commands| spawn(&mut commands))
            .add_systems(Update, (close_groups, reconcile, sync_tabs).chain());
        let detached = app
            .world_mut()
            .resource_mut::<ChatState>()
            .groups
            .detach(WindowId::Chat, ChatTab::Guild)
            .unwrap();
        app.update();

        let world = app.world_mut();
        let frame = hud_frame(world, detached);
        let tab_group = |world: &mut World| {
            world
                .query::<&TabButton>()
                .iter(world)
                .find(|button| button.0 == ChatTab::Guild)
                .unwrap()
                .1
        };
        assert_eq!(tab_group(world), detached);
        if via_escape {
            world.insert_resource(crate::escape::Escape::Close(detached));
            app.update();
        } else {
            let close = world
                .query::<(Entity, &CloseGroup)>()
                .iter(world)
                .find(|(_, close)| close.0 == detached)
                .unwrap()
                .0;
            crate::clicks::testing::click(&mut app, close);
        }
        assert!(app.world().get_entity(frame).is_err());
        let world = app.world_mut();
        assert_eq!(tab_group(world), WindowId::Chat);
        assert_eq!(
            world.resource::<ChatState>().groups.active(WindowId::Chat),
            Some(ChatTab::Guild)
        );
    }
}

fn hud_frame(world: &mut World, id: WindowId) -> Entity {
    world
        .query_filtered::<(Entity, &WindowId), With<crate::hud::HudRoot>>()
        .iter(world)
        .find(|(_, window)| **window == id)
        .unwrap()
        .0
}

#[test]
fn rebuilding_detached_chat_preserves_its_place_in_the_window_stack() {
    use crate::windows::{Shown, Stack, raise_opened, restack};
    use bevy::{ecs::system::RunSystemOnce, mesh::skinning::SkinnedMeshInverseBindposes};

    let inventory = WindowId::Inventory;
    let build_hud = |mut commands: Commands| crate::hud::spawn(&mut commands);
    for inventory_in_front in [false, true] {
        let mut app = crate::testing::app();
        app.init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<Assets<SkinnedMeshInverseBindposes>>()
            .add_systems(Startup, build_hud)
            .add_systems(
                Update,
                (raise_opened, restack, crate::inventory::update, reconcile).chain(),
            );
        app.world_mut().resource_mut::<Shown>().open(inventory);
        // Route observes the inventory after presentation has shown it.
        app.update();
        app.update();
        let detached = app
            .world_mut()
            .resource_mut::<ChatState>()
            .groups
            .detach(WindowId::Chat, ChatTab::Guild)
            .unwrap();
        app.update();
        if inventory_in_front {
            app.world_mut().resource_mut::<Stack>().raise(inventory);
        }
        app.update();
        let ids = [inventory, detached];
        let z = |world: &World, id| world.get::<GlobalZIndex>(id).unwrap().0;
        let frames = ids.map(|id| hud_frame(app.world_mut(), id));
        assert_eq!(
            z(app.world(), frames[0]) > z(app.world(), frames[1]),
            inventory_in_front
        );

        // Leave through the production root cleanup, then rebuild through
        // the same HUD builder as a newly loaded zone.
        app.world_mut()
            .run_system_once(|mut commands: Commands, mut scene: crate::zone::Scene| {
                scene.leave(&mut commands, &mut default());
            })
            .unwrap();
        assert!(
            frames
                .iter()
                .all(|&frame| app.world().get_entity(frame).is_err())
        );
        app.update();
        app.world_mut().run_system_once(build_hud).unwrap();
        let rebuilt_inventory = hud_frame(app.world_mut(), inventory);
        assert_eq!(
            app.world().get::<Node>(rebuilt_inventory).unwrap().display,
            Display::None
        );
        app.update();
        app.update();
        let rebuilt = ids.map(|id| hud_frame(app.world_mut(), id));
        assert_ne!(rebuilt[0], frames[0]);
        assert_ne!(rebuilt[1], frames[1]);
        assert_eq!(
            app.world().get::<Node>(rebuilt[0]).unwrap().display,
            Display::Flex
        );
        assert_eq!(
            z(app.world(), rebuilt[0]) > z(app.world(), rebuilt[1]),
            inventory_in_front
        );

        let world = app.world_mut();
        world.resource_mut::<ChatState>().groups.close(detached);
        app.update();
        assert!(
            !app.world()
                .resource::<Stack>()
                .front_to_back()
                .any(|id| id == detached)
        );
        let reopened = app
            .world_mut()
            .resource_mut::<ChatState>()
            .groups
            .detach(WindowId::Chat, ChatTab::Tell)
            .unwrap();
        assert_eq!(reopened, detached);
        app.update();
        assert_eq!(
            app.world().resource::<Stack>().front_to_back().next(),
            Some(reopened)
        );
    }
}

#[test]
fn an_empty_skinned_chat_strip_keeps_its_drop_target_without_a_client_hint() {
    let mut app = crate::testing::app();
    app.add_systems(
        Startup,
        |mut commands: Commands, mut art: crate::sheets::Art| {
            commands.spawn_empty().with_children(|parent| {
                tab_strip(parent, WindowId::Chat, false, None);
                for tab_frame in [None, Some(default())] {
                    skinned_output(
                        parent,
                        Node::default(),
                        (&mut art, tab_frame.as_ref()),
                        WindowId::Chat,
                    );
                }
            });
        },
    )
    .add_systems(Update, sync_tabs);
    let world = app.world_mut();
    for tab in ChatTab::ALL {
        world
            .resource_mut::<ChatState>()
            .groups
            .detach(WindowId::Chat, tab)
            .unwrap();
    }
    app.update();
    let world = app.world_mut();
    let strips: BTreeMap<_, _> = world
        .query_filtered::<(Entity, &TabStrip), With<crate::windows::KeepsPress>>()
        .iter(world)
        .map(|(entity, strip)| ((strip.bare, strip.skin.is_some()), entity))
        .collect();
    assert_eq!(
        strips.keys().copied().collect::<Vec<_>>(),
        [(false, false), (true, false), (true, true)]
    );
    for (&(_, framed), &entity) in &strips {
        let strip = world.get::<Node>(entity).unwrap();
        assert_eq!(strip.column_gap, px(if framed { 0 } else { 3 }));
    }
    let labels: Vec<_> = world
        .query::<(&Text, &ChildOf)>()
        .iter(world)
        .filter(|(text, _)| text.0 == "Drop a chat tab here")
        .map(|(_, parent)| parent.parent())
        .collect();
    assert_eq!(labels, [strips[&(false, false)]]);
}

#[test]
fn a_nested_chat_line_only_links_in_its_frontmost_viewport() {
    let mut app = crate::testing::app();
    app.add_systems(Update, crate::items::link_input);
    let world = app.world_mut();
    world
        .query_filtered::<&mut Window, With<PrimaryWindow>>()
        .single_mut(world)
        .unwrap()
        .set_physical_cursor_position(Some(bevy::math::DVec2::splat(50.0)));
    let node = ComputedNode {
        size: Vec2::splat(100.0),
        ..default()
    };
    let transform = UiGlobalTransform::from_translation(Vec2::splat(50.0));
    let viewport = world
        .spawn((
            Viewport,
            crate::windows::KeepsPress,
            node,
            transform,
            ComputedStackIndex(1),
        ))
        .id();
    let column = world.spawn(ChildOf(viewport)).id();
    let wrapper = world.spawn(ChildOf(column)).id();
    let paragraph = world
        .run_system_once(move |mut commands: Commands| {
            let mut paragraph = commands.spawn((
                LineId(1),
                node,
                transform,
                InheritedVisibility::VISIBLE,
                ChildOf(wrapper),
            ));
            paragraph.with_children(|parent| {
                links::spawn_text(parent, "https://example.com", Color::WHITE, Size::Small);
            });
            paragraph.id()
        })
        .unwrap();
    let span = world
        .query_filtered::<Entity, With<links::WebLink>>()
        .single(world)
        .unwrap();
    let mut block = ComputedTextBlock::default();
    // Register the span without depending on a font or glyph shaping.
    // The synthetic run below supplies the laid-out link's bounds.
    TextPipeline::default()
        .update_buffer(
            &Assets::default(),
            std::iter::once((
                span,
                1,
                bevy::text::TextElement::Text {
                    text: "",
                    font: &TextFont::default(),
                    color: Color::WHITE,
                    line_height: default(),
                    letter_spacing: default(),
                },
            )),
            LineBreak::NoWrap,
            Justify::Left,
            TextBounds::UNBOUNDED,
            1.0,
            &mut block,
            &mut default(),
            &mut default(),
            Vec2::splat(100.0),
            bevy::text::RemSize(16.0),
        )
        .unwrap();
    world.entity_mut(paragraph).insert((
        block,
        TextLayoutInfo {
            run_geometry: vec![RunGeometry {
                section_index: 0,
                bounds: Rect::new(0.0, 0.0, 100.0, 100.0),
                ..default()
            }],
            ..default()
        },
    ));
    app.update();
    assert_eq!(
        app.world().get::<Interaction>(span),
        Some(&Interaction::Hovered)
    );
    app.world_mut().spawn((
        Viewport,
        crate::windows::KeepsPress,
        node,
        transform,
        ComputedStackIndex(2),
    ));
    app.update();
    assert_eq!(
        app.world().get::<Interaction>(span),
        Some(&Interaction::None)
    );
}

#[test]
fn detached_chat_keeps_its_view_links_and_outgoing_channel() {
    let (mut app, receiver) = slash_app(true);
    app.init_resource::<crate::options::OptionsState>()
        .add_systems(Update, refresh.after(input))
        .add_systems(PostUpdate, scroll);
    let world = app.world_mut();
    let mut chat = world.resource_mut::<ChatState>();
    for line in crate::preview::chat_lines() {
        chat.history.push(line);
    }
    chat.groups.select(WindowId::Chat, ChatTab::Guild);
    let detached = chat
        .groups
        .detach(WindowId::Chat, ChatTab::Auction)
        .unwrap();
    chat.views.insert(
        ChatTab::Auction,
        TabView {
            offset: 35.0,
            follow: false,
            seen: 0,
            cleared: 0,
        },
    );
    chat.draft.replace("synthetic auction");
    let main_input = world.spawn((InputLabel, Bare, Text::default())).id();
    let float_input = world
        .spawn((InputLabel, Bare, InGroup(detached), Text::default()))
        .id();
    let main = world.spawn(Content::default()).id();
    let floating = world.spawn((Content::default(), InGroup(detached))).id();
    let viewport = world
        .spawn((
            Viewport,
            InGroup(detached),
            ScrollPosition::default(),
            ComputedNode {
                size: Vec2::new(200.0, 100.0),
                content_size: Vec2::new(200.0, 220.0),
                inverse_scale_factor: 1.0,
                ..default()
            },
        ))
        .id();
    world.resource_mut::<crate::keys::Typing>().composing = true;
    app.update();

    let world = app.world();
    let line = |column| world.get::<Children>(column).unwrap()[0];
    assert!(
        world
            .get::<Text>(line(main))
            .unwrap()
            .0
            .contains("Meet by the tunnel")
    );
    let auction = line(floating);
    let spans = world.get::<Children>(auction).unwrap();
    assert!(spans.iter().any(|span| {
        world
            .get::<TextSpan>(span)
            .is_some_and(|text| text.0.contains("WTS"))
    }));
    assert!(spans.iter().any(|span| {
        world
            .get::<crate::items::ItemButton>(span)
            .is_some_and(|link| link.item_id() == 42)
    }));
    assert_eq!(world.get::<Text>(main_input).unwrap().0, "");
    assert_eq!(
        world.get::<Text>(float_input).unwrap().0,
        "synthetic auction|"
    );
    assert!((world.get::<ScrollPosition>(viewport).unwrap().y - 35.0).abs() < f32::EPSILON);
    assert_eq!(world.resource::<ChatState>().history.revision(), 7);
    assert_eq!(
        world.resource::<ChatState>().views[&ChatTab::Auction].seen,
        0
    );

    app.world_mut().write_message(KeyboardInput {
        key_code: KeyCode::Enter,
        logical_key: Key::Enter,
        state: bevy::input::ButtonState::Pressed,
        text: None,
        repeat: false,
        window: Entity::PLACEHOLDER,
    });
    app.update();
    assert!(matches!(
        receiver.try_recv().unwrap(),
        ClientCommand::SendChat(OutboundChat::Auction(text)) if text == "synthetic auction"
    ));
    let chat = app.world().resource::<ChatState>();
    assert!(chat.views[&ChatTab::Auction].follow);
    assert_eq!(chat.history.revision(), 7);
}

#[test]
fn messages_do_not_force_a_scrolled_tab_back_to_latest() {
    let mut app = App::new();
    crate::keys::testing::install(&mut app);
    app.init_resource::<ChatState>()
        .init_resource::<Asks>()
        .insert_resource(crate::slash_commands::all())
        .init_resource::<crate::options::OptionsState>()
        .insert_resource(crate::online::OnlineState::new(false))
        .add_systems(Update, refresh);
    app.world_mut().spawn(Content::default());
    {
        let mut state = app.world_mut().resource_mut::<ChatState>();
        state.views.insert(
            ChatTab::All,
            TabView {
                follow: false,
                offset: 35.0,
                seen: 0,
                cleared: 0,
            },
        );
        for line in crate::preview::chat_lines() {
            state.history.push(line);
        }
    }
    app.update();
    let state = app.world().resource::<ChatState>();
    let view = state.views[&ChatTab::All];
    assert!(!view.follow);
    assert!((view.offset - 35.0).abs() < 0.001);
    assert_eq!(view.seen, 0);
    assert_eq!(state.history.unread(ChatTab::All, view.seen), 7);
}
#[test]
fn group_buttons_bind_answers_to_the_displayed_invitation() {
    use crate::online::{OnlineState, testing};
    use eq_client_core::{
        WorldEvent,
        group::{GroupUpdate, InvitationId, InvitationKind},
    };
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 7, testing::player(9));
    let offer = |id| {
        WorldEvent::Group(GroupUpdate::Invited {
            inviter: "Leader".into(),
            player: "Example".into(),
            kind: InvitationKind::Existing,
            id: InvitationId::new(id),
        })
    };
    testing::news(&mut online, [offer(1)]);
    let accept = crate::group::joining(online.world(), 7);
    let decline = crate::game_commands::group_command("disband", "", &online, 7);
    // `/invite` alone, as Ctrl+I runs it, accepts the waiting invitation.
    assert!(matches!(
        crate::game_commands::group_command("invite", "", &online, 7),
        ClientCommand::Group(Stamped { command: GroupCommand::Follow { inviter, invitation_id }, .. })
        if inviter == "Leader" && invitation_id == InvitationId::new(1)
    ));
    assert!(matches!(
        crate::game_commands::group_command("invite", "Someone", &online, 7),
        ClientCommand::Group(Stamped { command: GroupCommand::Invite { name }, .. }) if name == "Someone"
    ));
    assert!(
        matches!(&accept, ClientCommand::Group(Stamped { stamp: Stamp { session_id: 7, .. }, command: GroupCommand::Follow { inviter, invitation_id } })
        if inviter == "Leader" && *invitation_id == InvitationId::new(1))
    );
    assert!(
        matches!(&decline, ClientCommand::Group(Stamped { stamp: Stamp { session_id: 7, .. }, command: GroupCommand::Decline { inviter, invitation_id } })
        if inviter == "Leader" && *invitation_id == InvitationId::new(1))
    );
    testing::news(
        &mut online,
        [
            WorldEvent::Group(GroupUpdate::Declining {
                inviter: "Leader".into(),
            }),
            offer(2),
        ],
    );
    assert_ne!(crate::group::joining(online.world(), 7), accept);
    assert_ne!(
        crate::game_commands::group_command("disband", "", &online, 7),
        decline
    );
}

#[test]
fn a_boat_interaction_takes_its_own_script_scope_and_replaces_a_pending_boat_request() {
    use crate::piloting::Asked;
    let mut asks = Asks::default();
    let scope = crate::script::ExpectedWorld {
        admission_id: 1,
        zone: "test".into(),
    };
    let boat = Asked::Typed(eq_client_core::boats::Intent::Acquire);
    asks.ask_in(boat, Some(scope.clone()));
    // A right-click is native: it clears the script's scope, so the world
    // that ended withdraws nothing.
    asks.ask(Asked::Touched(8));
    assert_eq!(asks.withdraw_stale(None), None);
    assert_eq!(asks.waiting(), Some(&Asked::Touched(8)));
    // A script's interaction carries its own.
    asks.ask_in(Asked::Touched(9), Some(scope));
    assert_eq!(asks.waiting(), Some(&Asked::Touched(9)));
    assert!(asks.withdraw_stale(None).is_some());
    assert_eq!(asks.take::<Asked>(), None);
}

#[test]
fn typed_local_find_never_uses_the_gm_alias_or_sends_a_session_command() {
    let mut online = crate::online::OnlineState::new(true);
    crate::online::testing::admit(&mut online, 7, crate::online::testing::player(1));
    let mut chat = ChatState::default();
    let mut asks = Asks::default();
    let (send, receive) = std::sync::mpsc::sync_channel(2);
    let outbox = crate::outbox::Outbox::new(Some(send));
    let qol = Settings::default();
    assert!(
        commands::testing::typed(
            "/FiNd Guard Alrik",
            (&mut chat, &mut asks),
            &mut online,
            &outbox,
            &qol
        )
        .is_ok()
    );
    let request = asks.take::<crate::map::find::Request>().unwrap();
    assert_eq!(request.admission, Some(7));
    assert_eq!(request.words.trim(), "Guard Alrik");
    assert!(
        commands::testing::typed(
            "/fin Guard Alrik",
            (&mut chat, &mut asks),
            &mut online,
            &outbox,
            &qol
        )
        .is_ok()
    );
    assert!(asks.waiting::<crate::map::find::Request>().is_none());
    assert_eq!(
        receive.try_recv().err(),
        Some(std::sync::mpsc::TryRecvError::Empty)
    );
    assert_eq!(online.world().target().selected, None);
}

#[test]
fn titanium_defaults_draw_received_chat_types_and_restyle_when_an_override_is_set_or_reset() {
    use eq_client_core::WorldUpdate;
    let cases = [
        (0x148, [255, 255, 255]),
        (0x117, [255, 255, 255]),
        (0x118, [255, 255, 255]),
        (0x149, [255, 255, 255]),
        (0x10e, [90, 90, 255]),
        (0x122, [215, 154, 66]),
        (0x123, [110, 143, 176]),
    ];
    for bare in [true, false] {
        let (mut app, tx) = received_chat_app();
        app.init_resource::<crate::profile_files::Profile>()
            .init_resource::<crate::ViewerSettings>()
            .add_systems(Update, look.before(refresh));
        app.world_mut()
            .resource_mut::<crate::ViewerSettings>()
            .0
            .eq_directory = None;
        app.world_mut()
            .query::<&mut Content>()
            .single_mut(app.world_mut())
            .unwrap()
            .bare = bare;
        for (raw, _) in cases {
            tx.send(WorldUpdate::ServerMessage {
                string_id: 60001,
                arguments: Vec::new(),
                message_type: Some(raw),
            })
            .unwrap();
        }
        let drawn = |app: &mut App| {
            column(app)
                .into_iter()
                .map(|id| app.world().get::<TextColor>(id).unwrap().0)
                .collect::<Vec<_>>()
        };
        app.update();
        assert_eq!(
            drawn(&mut app),
            cases.map(|(_, [r, g, b])| Color::srgb_u8(r, g, b))
        );
        // User_73 addresses raw 0x148. An intentional black is a valid override.
        app.world_mut()
            .resource_mut::<crate::options::OptionsState>()
            .options
            .user_colors[73] = Some([0, 0, 0]);
        app.update();
        assert_eq!(drawn(&mut app)[0], Color::srgb_u8(0, 0, 0));
        app.world_mut()
            .resource_mut::<crate::options::OptionsState>()
            .options
            .user_colors[73] = None;
        app.update();
        assert_eq!(
            drawn(&mut app),
            cases.map(|(_, [r, g, b])| Color::srgb_u8(r, g, b))
        );
    }
}

#[test]
fn titanium_defaults_match_settings_slot_numbers_channel_kinds_and_upper_bound() {
    let look = ChatLook::default();
    for kind in 1..=86 {
        assert_eq!(
            look.message_color(255 + u32::from(kind)),
            Some(user_color_fallback(kind))
        );
    }
    assert_eq!(user_color_fallback(5), [0, 128, 0]);
    assert_eq!(look.message_color(0x155), Some([255, 155, 155]));
    let customized = ChatLook {
        colors: [(0x100, [12, 34, 56])].into(),
        font: None,
    };
    assert_eq!(customized.message_color(0x156), Some([12, 34, 56]));
    assert_eq!(customized.message_color(0xffff_ffff), None);
    assert_eq!(
        look.color(&ChatLine {
            channel: ChannelName::Ooc,
            ..system_line("Message")
        }),
        Color::srgb_u8(0, 128, 0)
    );
}

#[test]
fn tab_steps_a_tell_or_reply_target_line_through_the_senders() {
    let mut chat = ChatState::default();
    chat.draft.replace("/tell ");
    // No tells: both no-reply lines, and the line stays.
    chat.cycle_reply(true);
    assert_eq!(chat.contacts.asked, Some(crate::contacts::Asked::NoTells));
    assert_eq!(chat.draft.text(), "/tell ");
    for name in ["Gamma", "Beta", "Alpha"] {
        chat.contacts.lists.replies.heard(name);
    }
    // The whole line is replaced, starting from the second-newest.
    chat.draft.replace("/TELL someone hello");
    chat.cycle_reply(true);
    assert_eq!(chat.draft.text(), "/tell Beta ");
    chat.cycle_reply(false);
    assert_eq!(chat.draft.text(), "/tell Alpha ");
    chat.draft.replace(";rtarget");
    chat.cycle_reply(false);
    assert_eq!(chat.draft.text(), "/rtarget Gamma");
    // Shorter forms and other lines are left alone.
    for line in ["/t ", "/rt", "hello there"] {
        chat.draft.replace(line);
        chat.cycle_reply(true);
        assert_eq!(chat.draft.text(), line);
    }
    // A chat-server sender goes back the way it came.
    chat.contacts.lists.replies.heard(";Server.Friend");
    chat.draft.replace("/tell ");
    chat.cycle_reply(false);
    chat.cycle_reply(true);
    assert_eq!(chat.draft.text(), ";tell Server.Friend ");
    chat.draft.replace("/rtarget");
    chat.cycle_reply(false);
    chat.cycle_reply(true);
    assert_eq!(chat.draft.text(), "/rtarget Server.Friend");
}

#[test]
fn a_safe_lock_holds_channel_lines_and_departures_until_its_password() {
    let mut online = with_others("Friend");
    let (queue, received) = std::sync::mpsc::sync_channel(4);
    let outbox = crate::outbox::Outbox::new(Some(queue));
    let qol = Settings::default();
    let mut chat = ChatState::default();
    let mut asks = Asks::default();
    let mut run = |line: &str| {
        commands::testing::typed(line, (&mut chat, &mut asks), &mut online, &outbox, &qol).unwrap();
        let ids = asks
            .take_all::<crate::reports::ReportLine>()
            .iter()
            .map(super::super::reports::ReportLine::id)
            .collect::<Vec<_>>();
        (ids, asks.take::<crate::login::Departure>())
    };
    assert_eq!(run("/safel pw"), (vec![13291], None));
    for refused in [";1 hello", "/quit", "/exit", "/q"] {
        assert_eq!(run(refused), (vec![12095], None), "{refused}");
    }
    assert!(received.try_recv().is_err());
    assert_eq!(run("/safelock pw"), (vec![13289], None));
    assert_eq!(
        run("/quit"),
        (Vec::new(), Some(crate::login::Departure::Login))
    );
}

#[test]
fn typed_netstats_prints_the_latest_ping_times_and_sends_nothing() {
    let mut online = crate::online::OnlineState::new(true);
    crate::online::testing::admit(&mut online, 7, crate::online::testing::player(1));
    online.ping.reliable_average = 110;
    let mut chat = ChatState::default();
    let mut asks = Asks::default();
    let (send, receive) = std::sync::mpsc::sync_channel(2);
    let outbox = crate::outbox::Outbox::new(Some(send));
    let qol = Settings::default();
    assert!(
        commands::testing::typed(
            "/netstats",
            (&mut chat, &mut asks),
            &mut online,
            &outbox,
            &qol
        )
        .is_ok()
    );
    let lines: Vec<String> = chat
        .history
        .lines(ChatTab::All)
        .into_iter()
        .map(|(_, line)| line.message.text.clone())
        .collect();
    assert_eq!(lines.len(), 7);
    assert_eq!(lines[0], "Ping Times");
    assert_eq!(lines[1], "\u{a0}\u{a0}\u{a0}master 0");
    assert_eq!(lines[6], "\u{a0}\u{a0}\u{a0}reliable avg 110");
    assert_eq!(
        receive.try_recv().err(),
        Some(std::sync::mpsc::TryRecvError::Empty)
    );
}

#[test]
fn explicit_stop_song_clears_a_silent_melody_and_an_owed_step() {
    use crate::online::{OnlineState, testing};
    use eq_client_core::{SpellUpdate, WorldEvent};

    for owed in [false, true] {
        let mut online = OnlineState::new(true);
        let (queue, received) = std::sync::mpsc::sync_channel(2);
        let outbox = crate::outbox::Outbox::new(Some(queue));
        let mut player = testing::player(7);
        player.class = Some(8);
        player.memorized_spells[0] = Some(73);
        testing::admit(&mut online, 5, player);
        let refresh = || {
            WorldEvent::Spell(SpellUpdate::BarRefresh {
                slot: 0,
                spell_id: 73,
                reduction_ms: 0,
            })
        };
        assert_eq!(online.start_melody(vec![0, 1]), Some(0));
        if owed {
            testing::news(&mut online, [refresh()]);
        }
        let qol = Settings::default();
        assert!(commands::testing::game("/stopsong now", &mut online, &outbox, &qol).is_err());
        let casting = online.world().casting();
        assert_eq!(casting.melody.gems(), &[0, 1]);
        assert_eq!(casting.melody.due(), owed);
        assert!(casting.singing.is_none());
        commands::testing::game("/stopsong", &mut online, &outbox, &qol).unwrap();
        assert!(matches!(
            received.try_recv(),
            Ok(ClientCommand::Casting(Stamped {
                stamp: Stamp { session_id: 5, .. },
                command: CastCommand::StopSong
            }))
        ));
        assert!(received.try_recv().is_err());
        assert_eq!(online.world().casting().melody.gems(), &[] as &[u8]);
        assert_eq!(online.take_melody_step(std::time::Instant::now()), None);
        testing::news(&mut online, [refresh()]);
        assert_eq!(online.take_melody_step(std::time::Instant::now()), None);
    }
}
