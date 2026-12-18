//! `/guilddelete`: nothing goes but the leader's Yes.
use super::*;
use crate::{
    clicks::testing as clicks,
    confirm::{self, AnswerButton, QuestionText},
    online::testing,
};
use eq_client_core::chat::ChatTab;
use eq_client_core::stamp::Stamped;
use std::sync::mpsc::Receiver;

/// Installed lines in a made-up wording, by the ids the program reads.
const STRINGS: &str = "EQST0002
0 2
9059 Leaders only.
9060 Disband for good?
9061 Gone.
";

/// A player of guild 3 at this rank in admission 5, with the dialog's Yes,
/// No and text.
fn app(rank: Option<GuildRank>) -> (App, Receiver<ClientCommand>, [Entity; 3]) {
    let (sender, receiver) = std::sync::mpsc::sync_channel(8);
    let mut online = OnlineState::new(false);
    let mut player = testing::player(7);
    player.listing.guild = Some(3);
    player.listing.guild_rank = rank;
    testing::admit(&mut online, 5, player);
    let mut app = crate::testing::app();
    app.insert_resource(online)
        .insert_resource(Outbox::new(Some(sender)))
        .init_resource::<ChatState>()
        .init_resource::<Dialog>()
        .init_resource::<Disbanding>()
        .insert_resource(Messages::parse(STRINGS))
        .add_systems(
            Update,
            (confirm::buttons, commands, confirm::window, confirm::show).chain(),
        );
    let yes = app
        .world_mut()
        .spawn((Interaction::None, AnswerButton(true)))
        .id();
    let no = app
        .world_mut()
        .spawn((Interaction::None, AnswerButton(false)))
        .id();
    let text = app.world_mut().spawn((QuestionText, Text::default())).id();
    (app, receiver, [yes, no, text])
}

fn typed(app: &mut App, line: &str) {
    let mut chat = app.world_mut().resource_mut::<ChatState>();
    assert_eq!(crate::chat::client_request(line, &mut chat), Some(Ok(())));
    app.update();
}

fn lines(app: &App) -> Vec<String> {
    app.world()
        .resource::<ChatState>()
        .history
        .lines(ChatTab::All)
        .into_iter()
        .map(|(_, line)| line.message.text.clone())
        .collect()
}

fn question(app: &App) -> Option<Question> {
    app.world().resource::<Dialog>().question()
}

#[test]
fn only_the_whole_word_is_the_command() {
    assert_eq!(Command::typed("/guilddelete"), Some(Command::Disband));
    assert_eq!(Command::typed("/GuildDelete now"), Some(Command::Disband));
    assert_eq!(Command::typed("/guildd"), None);
    assert_eq!(Command::typed("/guilddel"), None);
}

#[test]
fn anyone_but_the_leader_hears_9059_and_nothing_is_asked_or_sent() {
    for rank in [None, Some(GuildRank::Member), Some(GuildRank::Officer)] {
        let (mut app, receiver, _) = app(rank);
        typed(&mut app, "/guilddelete");
        assert_eq!(lines(&app), ["Leaders only."], "{rank:?}");
        assert_eq!(question(&app), None);
        app.update();
        assert!(receiver.try_recv().is_err());
    }
}

#[test]
fn the_command_alone_only_asks_and_yes_sends_once_and_says_9061() {
    let (mut app, receiver, [yes, _, text]) = app(Some(GuildRank::Leader));
    typed(&mut app, "/guilddelete");
    assert_eq!(question(&app), Some(Question::GuildDisband));
    app.update();
    assert_eq!(
        app.world().get::<Text>(text).unwrap().0,
        "Disband for good?"
    );
    // Asking sends nothing, however many frames pass.
    for _ in 0..3 {
        app.update();
    }
    assert!(receiver.try_recv().is_err());
    assert_eq!(lines(&app), Vec::<String>::new());
    clicks::click(&mut app, yes);
    assert!(matches!(
        receiver.try_recv(),
        Ok(ClientCommand::Guild(Stamped {
            stamp: Stamp { session_id: 5, .. },
            command: GuildCommand::Disband,
        }))
    ));
    assert_eq!(lines(&app), ["Gone."]);
    app.update();
    assert!(receiver.try_recv().is_err());
    assert_eq!(question(&app), None);
}

#[test]
fn no_the_twenty_seconds_running_out_and_the_session_ending_send_nothing() {
    // No.
    let (mut app, receiver, [_, no, _]) = app(Some(GuildRank::Leader));
    typed(&mut app, "/guilddelete");
    clicks::click(&mut app, no);
    app.update();
    assert_eq!(question(&app), None);
    assert!(app.world().resource::<Disbanding>().asking.is_none());
    assert!(receiver.try_recv().is_err());
    assert_eq!(lines(&app), Vec::<String>::new());

    // Twenty seconds: the question goes, and a late Yes answers nothing.
    let (mut app, receiver, [yes, ..]) = self::app(Some(GuildRank::Leader));
    typed(&mut app, "/guilddelete");
    app.update();
    let mut disbanding = app.world_mut().resource_mut::<Disbanding>();
    // A second short of the wait, so the real clock's own progress between
    // here and the next update (a busy parallel test run) cannot run it out.
    disbanding.asking.as_mut().unwrap().1 -=
        DISBAND_WAIT.checked_sub(Duration::from_secs(1)).unwrap();
    app.update();
    assert_eq!(question(&app), Some(Question::GuildDisband), "not yet");
    let mut disbanding = app.world_mut().resource_mut::<Disbanding>();
    disbanding.asking.as_mut().unwrap().1 -= Duration::from_secs(1);
    app.update();
    assert_eq!(question(&app), None);
    clicks::click(&mut app, yes);
    app.update();
    assert!(receiver.try_recv().is_err());
    assert_eq!(lines(&app), Vec::<String>::new());

    // A Yes on the very frame the wait runs out is too late as well.
    let (mut app, receiver, [yes, ..]) = self::app(Some(GuildRank::Leader));
    typed(&mut app, "/guilddelete");
    let mut disbanding = app.world_mut().resource_mut::<Disbanding>();
    disbanding.asking.as_mut().unwrap().1 -= DISBAND_WAIT;
    clicks::click(&mut app, yes);
    app.update();
    assert_eq!(question(&app), None);
    assert!(app.world().resource::<Disbanding>().asking.is_none());
    assert!(receiver.try_recv().is_err());
    assert_eq!(lines(&app), Vec::<String>::new());

    // The admission ending.
    let (mut app, receiver, [yes, ..]) = self::app(Some(GuildRank::Leader));
    typed(&mut app, "/guilddelete");
    let mut online = app.world_mut().resource_mut::<OnlineState>();
    testing::admit(&mut online, 6, {
        let mut player = testing::player(7);
        player.listing.guild = Some(3);
        player.listing.guild_rank = Some(GuildRank::Leader);
        player
    });
    app.update();
    assert_eq!(question(&app), None);
    clicks::click(&mut app, yes);
    app.update();
    assert!(receiver.try_recv().is_err());
}
