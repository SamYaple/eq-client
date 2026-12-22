use super::*;
use crate::online::{OnlineState, testing};
use eq_client_core::WorldEvent;
use eq_client_core::stamp::{Stamp, Stamped};

fn admitted(capabilities: Vec<Capability>) -> OnlineState {
    let mut online = OnlineState::new(true);
    testing::news(
        &mut online,
        [WorldEvent::Entered {
            capabilities,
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
    online
}

#[test]
fn each_command_goes_as_the_program_sends_it() {
    // Slash and all for the channel commands, `;N` for a channel's
    // message (read R49-12 e).
    for (typed_line, words) in [
        ("/join general, trade:secret", "/join general, trade:secret"),
        ("/leave general", "/leave general"),
        ("/leave", "/leave"),
        ("/leave ", "/leave"),
        ("/leaveall", "/leaveall"),
        ("/list", "/list"),
        ("/list general", "/list general"),
        ("/announce", "/announce"),
        ("/announce on", "/announce on"),
        ("/1 hello there", ";1 hello there"),
        ("/10 last slot", ";10 last slot"),
        ("/chat password general secret", "/password general secret"),
        ("/chat KICK general Someone", "/KICK general Someone"),
        ("/JOIN Loud", "/join Loud"),
    ] {
        assert_eq!(
            typed(typed_line),
            Some(Ok(Asked::Send(words.to_owned()))),
            "{typed_line}"
        );
        // The server skips a command's first byte, so each starts with
        // the `/` or `;` the network library requires.
        assert!(words.starts_with(['/', ';']), "{words}");
    }
    // `/autojoin` keeps its list and sends nothing.
    assert_eq!(
        typed("/autojoin general, trade:secret"),
        Some(Ok(Asked::AutoJoin("general, trade:secret".into())))
    );
}

#[test]
fn what_needs_words_asks_for_them_and_the_rest_is_not_these_commands() {
    for line in ["/join", "/3", "/3 ", "/chat", "/autojoin"] {
        assert!(matches!(typed(line), Some(Err(_))), "{line}");
    }
    // Only the channel words go: mail, friends, ignore and saved
    // channels never reach the chat server from here.
    for line in [
        "/chat mailto Someone \"subject\" body",
        "/chat MAILTO Someone",
        "/chat setmessagestatus 1 2",
        "/chat getbody 1",
        "/chat selectmailbox 0",
        "/chat buddy add Someone",
        "/chat ignoreplayer Someone",
        "/chat set general",
        "/chat 1 hello",
        "/chat #general hello",
    ] {
        let word = line.split_whitespace().nth(1).unwrap();
        assert_eq!(
            typed(line),
            Some(Err(format!(
                "/chat does not send {word} to the chat server."
            ))),
            "{line}"
        );
    }
    assert_eq!(
        typed("/chat KICK general Someone"),
        Some(Ok(Asked::Send("/KICK general Someone".into())))
    );
    for line in ["/11 hi", "/0 hi", "/say hi", "hello", "/joinx a"] {
        assert_eq!(typed(line), None, "{line}");
    }
    // A typed abbreviation reaches here spelled out, and /1 is the
    // table's own name, not a start of /10.
    assert_eq!(
        crate::commands::spelled("/leavea").as_deref(),
        Some("/leaveall")
    );
    assert_eq!(crate::commands::spelled("/1 hi").as_deref(), Some("/1 hi"));
}

#[test]
fn channel_lines_read_with_their_slot_and_keep_the_servers_links() {
    use eq_client_core::world::{ChannelLine, Notice};
    let said = |line: ChannelLine| {
        let mut lines = crate::notices::wording(&Notice::Channel(line), None);
        assert_eq!(lines.len(), 1);
        lines.remove(0).1
    };
    let text = eq_client_core::chat::RichText::from("selling a sword");
    let message = |slot| ChannelLine::Message {
        channel: "trade".into(),
        slot,
        sender: "Other".into(),
        text: text.clone(),
    };
    let line = said(message(Some(2)));
    assert_eq!(line.words.text, "Other tells trade:2, 'selling a sword'");
    assert_eq!(line.source, eq_client_core::chat::Source::Server);
    assert_eq!(
        said(message(None)).words.text,
        "Other tells trade, 'selling a sword'"
    );
    assert_eq!(
        said(ChannelLine::Member {
            channel: "trade".into(),
            name: "Other".into(),
            joined: true,
        })
        .words
        .text,
        "Other has entered channel trade."
    );
    let notice = said(ChannelLine::Notice("Channels: general(3)".into()));
    assert_eq!(notice.words.text, "Channels: general(3)");
    assert_eq!(notice.source, eq_client_core::chat::Source::Server);
    assert_eq!(
        said(ChannelLine::Lost).source,
        eq_client_core::chat::Source::Client
    );
}

#[test]
fn a_command_goes_only_where_the_session_offers_channels() {
    let mut app = App::new();
    let (queue, received) = std::sync::mpsc::sync_channel(4);
    let mut online = admitted(vec![Capability::ChatChannels]);
    testing::news(
        &mut online,
        [WorldEvent::ChannelLink(
            eq_network_game::chat_server::ChannelLink::Up,
        )],
    );
    app.insert_resource(online)
        .insert_resource(Outbox::new(Some(queue)))
        .init_resource::<ChatState>()
        .add_systems(Update, answers);
    app.world_mut()
        .resource_mut::<ChatState>()
        .channel_asked
        .push(Asked::Send("/join general".into()));
    app.update();
    match received.try_recv().unwrap() {
        ClientCommand::Chat(Stamped {
            stamp: Stamp { session_id, .. },
            command: ChatCommand::Channel { text, .. },
        }) => {
            assert_eq!(session_id, 5);
            assert_eq!(text, "/join general");
        }
        other => panic!("{other:?}"),
    }
    assert!(received.try_recv().is_err());

    // A zone whose world opened no link: refused, nothing sent.
    app.insert_resource(admitted(Vec::new()));
    app.world_mut()
        .resource_mut::<ChatState>()
        .channel_asked
        .push(Asked::Send(";1 hello".into()));
    app.update();
    assert!(received.try_recv().is_err());
    // The program says nothing here; this line is
    // labelled departure `chat-link-down-said`.
    assert_eq!(
        app.world().resource::<ChatState>().newest(),
        "You are not connected to the chat server."
    );
}

#[test]
fn the_autojoin_list_is_ours_then_the_characters_then_the_installations() {
    let some = |text: &str| Some(text.to_owned());
    assert_eq!(
        autojoin_list(Some("ours"), some("character"), some("default")),
        some("ours")
    );
    assert_eq!(
        autojoin_list(None, some(" character "), some("default")),
        some("character")
    );
    assert_eq!(autojoin_list(None, None, some("default")), some("default"));
    // `NONE`, the program's default, joins nothing, whoever set it; so
    // does nothing set at all.
    assert_eq!(autojoin_list(None, some("none"), some("default")), None);
    assert_eq!(autojoin_list(Some("NONE"), some("character"), None), None);
    assert_eq!(autojoin_list(None, None, None), None);
}

/// An app with the channel systems, a session with a link offered,
/// and what it sends.
fn channel_app() -> (App, std::sync::mpsc::Receiver<ClientCommand>) {
    let mut app = App::new();
    let (queue, received) = std::sync::mpsc::sync_channel(4);
    app.insert_resource(admitted(vec![Capability::ChatChannels]))
        .insert_resource(Outbox::new(Some(queue)))
        .init_resource::<ChatState>()
        .init_resource::<crate::profile_files::Profile>()
        .insert_resource(crate::options::OptionsState::default())
        .add_systems(Update, (answers, autojoin).chain());
    (app, received)
}

#[test]
fn autojoin_keeps_the_list_in_our_options_and_sends_nothing_now() {
    let (mut app, received) = channel_app();
    app.world_mut()
        .resource_mut::<ChatState>()
        .channel_asked
        .push(Asked::AutoJoin("general, trade:secret".into()));
    app.update();
    assert!(received.try_recv().is_err());
    assert_eq!(
        app.world()
            .resource::<crate::options::OptionsState>()
            .options
            .channel_autojoin
            .map(|list| list.as_str().to_owned())
            .as_deref(),
        Some("general, trade:secret")
    );
    assert_eq!(
        app.world().resource::<ChatState>().newest(),
        "You will join general, trade each time you log in."
    );
}

#[test]
fn a_login_taken_while_entering_the_world_joins_once_the_character_is_in() {
    // The chat server can take the login before the admission lands:
    // the autojoin waits for it, then reads that character's options.
    let (queue, received) = std::sync::mpsc::sync_channel(4);
    let mut app = App::new();
    app.insert_resource(OnlineState::new(true))
        .insert_resource(Outbox::new(Some(queue)))
        .init_resource::<ChatState>()
        .insert_resource(crate::options::OptionsState::default())
        .add_systems(Update, (answers, autojoin).chain());
    let up = WorldEvent::ChannelLink(eq_network_game::chat_server::ChannelLink::Up);
    testing::news(&mut app.world_mut().resource_mut::<OnlineState>(), [up]);
    app.update();
    app.update();
    assert!(received.try_recv().is_err());
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Entered {
            capabilities: vec![Capability::ChatChannels],
            choices: Vec::new(),
            session_id: 5,
            zone: "qeytoqrg".into(),
            player: Box::new(testing::player(7)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }],
    );
    testing::connect(&mut app.world_mut().resource_mut::<OnlineState>(), true);
    keeping(&mut app, "general");
    app.update();
    match received.try_recv().unwrap() {
        ClientCommand::Chat(Stamped {
            command: ChatCommand::Channel { text, .. },
            ..
        }) => assert_eq!(text, "/join general"),
        other => panic!("{other:?}"),
    }
    app.update();
    assert!(received.try_recv().is_err());
}

#[test]
fn with_no_link_up_a_command_says_not_connected_and_sends_nothing() {
    let (mut app, received) = channel_app();
    let link = |link| WorldEvent::ChannelLink(link);
    for news in [
        // Before the link takes the login.
        None,
        // After it has ended.
        Some(eq_network_game::chat_server::ChannelLink::Lost {
            reason: eq_network_game::chat_server::LinkLoss::Dropped,
        }),
    ] {
        if let Some(news) = news {
            testing::news(
                &mut app.world_mut().resource_mut::<OnlineState>(),
                [
                    link(eq_network_game::chat_server::ChannelLink::Up),
                    link(news),
                ],
            );
            app.update();
            while received.try_recv().is_ok() {}
        }
        app.world_mut()
            .resource_mut::<ChatState>()
            .channel_asked
            .push(Asked::Send(";1 x".into()));
        app.update();
        assert!(received.try_recv().is_err());
        assert_eq!(
            app.world().resource::<ChatState>().newest(),
            "You are not connected to the chat server."
        );
    }
}

#[test]
fn an_autojoin_of_none_says_no_channels() {
    let (mut app, _received) = channel_app();
    app.world_mut()
        .resource_mut::<ChatState>()
        .channel_asked
        .push(Asked::AutoJoin("NONE".into()));
    app.update();
    assert_eq!(
        app.world().resource::<ChatState>().newest(),
        "You will join no channels when you log in."
    );
}

/// The character's own options keep `list`, as after their load.
fn keeping(app: &mut App, list: &str) {
    let playing = crate::profile_files::playing(app.world().resource::<OnlineState>().world());
    let mut options = app
        .world_mut()
        .resource_mut::<crate::options::OptionsState>();
    options.following(playing);
    options.options.channel_autojoin = eq_client_core::options::AutoJoin::new(list);
}

#[test]
fn each_login_to_the_chat_server_joins_the_autojoin_list_once() {
    let (mut app, received) = channel_app();
    keeping(&mut app, "general, trade:secret");
    app.update();
    // Nothing before the link takes the login.
    assert!(received.try_recv().is_err());
    let up = || WorldEvent::ChannelLink(eq_network_game::chat_server::ChannelLink::Up);
    testing::news(&mut app.world_mut().resource_mut::<OnlineState>(), [up()]);
    app.update();
    app.update();
    match received.try_recv().unwrap() {
        // The password goes to the chat server, as the program sends it.
        ClientCommand::Chat(Stamped {
            command: ChatCommand::Channel { text, .. },
            ..
        }) => {
            assert_eq!(text, "/join general, trade:secret");
        }
        other => panic!("{other:?}"),
    }
    assert!(received.try_recv().is_err());
    assert_eq!(
        app.world().resource::<ChatState>().newest(),
        "Autojoining channels: general, trade"
    );
    // A later link, after a loss, joins again, once.
    testing::news(&mut app.world_mut().resource_mut::<OnlineState>(), [up()]);
    app.update();
    assert!(matches!(
        received.try_recv().unwrap(),
        ClientCommand::Chat(Stamped {
            command: ChatCommand::Channel { .. },
            ..
        })
    ));
    assert!(received.try_recv().is_err());
}
