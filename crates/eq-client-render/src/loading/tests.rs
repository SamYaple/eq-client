use super::*;
use crate::online::{OnlineState, testing};
use eq_client_core::WorldEvent;
use eq_client_core::{ZoningAnswer, stamp::Admitted};
use std::time::Duration;

fn app(online: bool) -> App {
    let mut app = App::new();
    app.insert_resource(OnlineState::new(online))
        .init_resource::<Time>()
        .init_resource::<Loading>()
        .init_resource::<crate::windows::Covered>()
        .add_systems(Update, track);
    app
}

/// Runs a frame this many seconds after the last, and says whether the
/// cover is up.
fn after(app: &mut App, seconds: f32) -> bool {
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_secs_f32(seconds));
    app.update();
    let covered = app.world().resource::<Loading>().covered();
    // The windows are arranged for as long.
    let windows = *app.world().resource::<crate::windows::Covered>();
    assert_eq!(windows, crate::windows::Covered(covered));
    covered
}

fn online(app: &mut App) -> Mut<'_, OnlineState> {
    app.world_mut().resource_mut::<OnlineState>()
}

fn transfer(app: &mut App) {
    testing::news(
        &mut online(app),
        [WorldEvent::ZoneTransfer(eq_client_core::ZoneOffer {
            zone_id: 2,
            instance_id: 0,
            position: eq_client_core::WorldPosition::default(),
            reason: 0,
            to_bind: true,
            solicited: true,
        })],
    );
}

#[test]
fn a_transfer_covers_the_old_zone_until_the_new_one_has_settled() {
    let mut app = app(true);
    assert!(!after(&mut app, 0.0));
    // Enter World: the zone's first moments stay covered.
    testing::admit(&mut online(&mut app), 1, testing::player(7));
    assert!(after(&mut app, 0.0));
    assert!(after(&mut app, 0.1));
    assert!(!after(&mut app, SETTLE));
    // Gate: the old zone is covered for the whole transfer.
    transfer(&mut app);
    assert!(after(&mut app, 0.0));
    assert!(after(&mut app, MOST + 10.0));
    // One that hangs shows the old zone again until a zone admits the
    // player.
    assert!(!after(&mut app, STUCK));
    assert!(!after(&mut app, 60.0));
    // The new zone's admission keeps it up until it has settled.
    testing::admit(&mut online(&mut app), 2, testing::player(7));
    assert!(after(&mut app, 0.1));
    assert!(!after(&mut app, SETTLE));
    assert!(!after(&mut app, 1.0));
}

#[test]
fn the_cover_waits_for_the_spawns_around_the_player_but_not_for_ever() {
    let mut app = app(true);
    app.init_resource::<crate::entities::NearbyEntities>();
    testing::admit(&mut online(&mut app), 1, testing::player(7));
    assert!(after(&mut app, 0.0));
    assert!(after(&mut app, SETTLE));
    assert!(after(&mut app, 1.0));
    app.world_mut()
        .resource_mut::<crate::entities::NearbyEntities>()
        .set_settled(true);
    assert!(!after(&mut app, 0.0));
    // Spawns that never all come in lift it once it has waited its most.
    app.world_mut()
        .resource_mut::<crate::entities::NearbyEntities>()
        .set_settled(false);
    transfer(&mut app);
    testing::admit(&mut online(&mut app), 2, testing::player(7));
    assert!(after(&mut app, 0.0));
    assert!(after(&mut app, MOST - 0.5));
    assert!(!after(&mut app, 0.5));
}

/// Loads the admitted zone's scene in the background until `release`
/// is used, and takes it once it is done, as the next batch does.
fn load_scene(app: &mut App, release: &std::sync::mpsc::Sender<()>) {
    release.send(()).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while !testing::take_scene(&mut online(app)) {
        assert!(std::time::Instant::now() < deadline, "the load never ended");
        std::thread::yield_now();
    }
}

#[test]
fn the_cover_waits_for_the_zone_to_load_but_not_for_ever() {
    let mut app = app(true);
    testing::admit(&mut online(&mut app), 1, testing::player(7));
    let release = testing::hold_scene(&mut online(&mut app));
    assert!(after(&mut app, 0.0));
    // The spawns' limit counts from the scene, not the admission.
    assert!(after(&mut app, MOST + 1.0));
    load_scene(&mut app, &release);
    assert!(after(&mut app, 0.0));
    assert!(after(&mut app, 0.1));
    assert!(!after(&mut app, SETTLE));
    // A load that hangs lifts it once it has waited as long as a stuck
    // transfer.
    testing::admit(&mut online(&mut app), 2, testing::player(7));
    let _held = testing::hold_scene(&mut online(&mut app));
    assert!(after(&mut app, 0.0));
    assert!(after(&mut app, STUCK - 1.0));
    assert!(!after(&mut app, 2.0));
}

#[test]
fn spawns_that_never_all_come_in_hold_the_cover_at_most_after_the_scene() {
    let mut app = app(true);
    app.init_resource::<crate::entities::NearbyEntities>();
    testing::admit(&mut online(&mut app), 1, testing::player(7));
    let release = testing::hold_scene(&mut online(&mut app));
    assert!(after(&mut app, 0.0));
    assert!(after(&mut app, 2.0));
    load_scene(&mut app, &release);
    // A model that never loads leaves the spawns unsettled, and the
    // cover still lifts once it has waited its most after the scene.
    assert!(after(&mut app, 0.0));
    assert!(after(&mut app, MOST - 0.5));
    assert!(!after(&mut app, 1.0));
}

#[test]
fn a_refused_transfer_a_camp_or_an_ended_session_lifts_the_cover() {
    let mut app = app(true);
    testing::admit(&mut online(&mut app), 1, testing::player(7));
    after(&mut app, 0.0);
    assert!(!after(&mut app, SETTLE));
    transfer(&mut app);
    assert!(after(&mut app, 0.0));
    testing::news(
        &mut online(&mut app),
        [WorldEvent::ZoningAnswer(Admitted {
            session_id: 1,
            event: ZoningAnswer::TransferRejected {
                reason: eq_client_core::ZoneRejection::Server(0),
            },
        })],
    );
    assert!(!after(&mut app, 0.0));
    // Camped, character select has its own cover.
    transfer(&mut app);
    assert!(after(&mut app, 0.0));
    testing::news(
        &mut online(&mut app),
        [WorldEvent::Camp(eq_client_core::CampStatus::Camped)],
    );
    assert!(!after(&mut app, 0.0));
    // An ended session shows why it ended.
    testing::admit(&mut online(&mut app), 3, testing::player(7));
    transfer(&mut app);
    assert!(after(&mut app, 0.0));
    testing::link(&mut online(&mut app), eq_client_core::world::Link::Ended);
    assert!(!after(&mut app, 0.0));
}

#[test]
fn offline_nothing_is_covered() {
    let mut app = app(false);
    testing::admit(&mut online(&mut app), 1, testing::player(7));
    assert!(!after(&mut app, 0.0));
    transfer(&mut app);
    assert!(!after(&mut app, 0.0));
}

#[test]
fn the_installed_clients_picture_and_line_make_the_cover_or_it_stays_plain() {
    let install = std::env::temp_dir().join(format!("eq-render-loading-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&install);
    std::fs::create_dir_all(install.join("Resources")).unwrap();
    image::RgbImage::new(64, 48)
        .save(install.join("Resources/loadscreen.jpg"))
        .unwrap();
    let strings = crate::hud::messages::Messages::parse("EQST0002\n0 1\n12387 Example line\n");
    let titanium = read(Some(&install), InstalledClient::Titanium, Some(&strings));
    let no_line = read(Some(&install), InstalledClient::Titanium, None);
    let mac = read(Some(&install), InstalledClient::EqMac, Some(&strings));
    std::fs::remove_file(install.join("Resources/loadscreen.jpg")).unwrap();
    let missing = read(Some(&install), InstalledClient::Titanium, Some(&strings));
    std::fs::remove_dir_all(&install).unwrap();
    let (pixels, line) = titanium.unwrap();
    assert_eq!(pixels.dimensions(), (64, 48));
    assert_eq!(line.as_deref(), Some("Example line"));
    assert_eq!(no_line.unwrap().1, None);
    assert!(mac.is_none());
    assert!(missing.is_none());
    assert!(read(None, InstalledClient::Titanium, Some(&strings)).is_none());
}

/// The words on the cover, and whether it draws a picture.
fn drawn(screen: Screen, mode: usize) -> (Vec<String>, bool) {
    let mut app = App::new();
    app.insert_resource(screen).add_systems(
        Startup,
        move |mut commands: Commands, screen: Res<Screen>| {
            cover(&mut commands, &screen, Cover, Display::Flex, mode);
        },
    );
    app.update();
    let words = app
        .world_mut()
        .query::<&Text>()
        .iter(app.world())
        .map(|text| text.0.clone())
        .collect();
    let pictured = app
        .world_mut()
        .query::<&ImageNode>()
        .iter(app.world())
        .next()
        .is_some();
    (words, pictured)
}

#[test]
fn the_cover_draws_the_picture_with_its_line_or_the_word() {
    assert_eq!(drawn(Screen::default(), 1), (vec![WORD.to_owned()], false));
    let picture = Some((Handle::default(), Vec2::new(640.0, 480.0)));
    assert_eq!(
        drawn(
            Screen {
                picture: picture.clone(),
                line: Some("Example line".into()),
                ..Screen::default()
            },
            1
        ),
        (vec!["Example line".to_owned()], true)
    );
    assert_eq!(
        drawn(
            Screen {
                picture,
                ..Screen::default()
            },
            1
        ),
        (vec![WORD.to_owned()], true)
    );
}

#[test]
fn none_keeps_the_loading_cover_but_omits_its_art_and_words() {
    assert_eq!(drawn(Screen::pictured_for_tests(), 0), (Vec::new(), false));
}

#[test]
fn the_bar_fills_with_the_move_and_says_the_messages_first_sentence() {
    use eq_client_core::chat::{ChannelName, ChatLine, Message, Source};
    let mut app = App::new();
    app.init_resource::<Loading>()
        .insert_resource(Screen {
            picture: Some((Handle::default(), Vec2::new(640.0, 480.0))),
            line: Some("Example line".into()),
            ..Screen::default()
        })
        .add_systems(Startup, spawn)
        .add_systems(Update, fill);
    app.update();
    let bar = |app: &mut App| {
        let width = app
            .world_mut()
            .query_filtered::<&Node, With<BarFill>>()
            .single(app.world())
            .unwrap()
            .width;
        let words = app
            .world_mut()
            .query_filtered::<&Text, With<BarWords>>()
            .single(app.world())
            .unwrap()
            .0
            .clone();
        (width, words)
    };
    assert_eq!(bar(&mut app), (percent(10), "Example line".to_owned()));
    let steps = [
        (Phase::Arriving(0.0, None), false, 40),
        (Phase::Arriving(0.0, Some(1.0)), false, 70),
        (Phase::Arriving(0.0, Some(1.0)), true, 100),
    ];
    for (phase, settled, filled) in steps {
        let mut loading = app.world_mut().resource_mut::<Loading>();
        loading.phase = phase;
        loading.settled = settled;
        app.update();
        assert_eq!(bar(&mut app).0, percent(filled));
    }
    app.init_resource::<crate::chat::ChatState>()
        .init_resource::<eq_client_state::asks::Asks>();
    app.update();
    // A chat with no message of the day yet keeps the string table's line.
    assert_eq!(bar(&mut app).1, "Example line");
    let said = |channel, text: &str| ChatLine {
        channel,
        message_type: None,
        tongue: None,
        sender: None,
        target: None,
        message: Message {
            message: None,
            message_hex: None,
            text: text.into(),
            item_links: vec![],
        },
        source: Source::Server,
    };
    let mut chat = app.world_mut().resource_mut::<crate::chat::ChatState>();
    chat.history.push(said(
        ChannelName::Motd,
        "Welcome to Example World! Please read the rules. See example.org.",
    ));
    chat.history.push(said(ChannelName::Say, "Example say"));
    app.update();
    // The message's first sentence, on one line the bar ends.
    assert_eq!(bar(&mut app).1, "Welcome to Example World");
    let layout = app
        .world_mut()
        .query_filtered::<&TextLayout, With<BarWords>>()
        .single(app.world())
        .unwrap()
        .linebreak;
    assert_eq!(layout, LineBreak::NoWrap);
    let clipped = app
        .world_mut()
        .query_filtered::<&Node, (Without<BarFill>, Without<BarWords>)>()
        .iter(app.world())
        .any(|node| node.width == px(BAR.0) && node.overflow == Overflow::clip());
    assert!(clipped, "the bar clips its words");
}

#[test]
fn the_bars_words_are_the_messages_first_sentence() {
    assert_eq!(first_sentence("Welcome to X! Be nice."), "Welcome to X");
    assert_eq!(first_sentence("Hello there. Bye"), "Hello there");
    assert_eq!(first_sentence("Ready? Go"), "Ready");
    assert_eq!(first_sentence("No mark at all"), "No mark at all");
    assert_eq!(first_sentence("See example.org. Bye"), "See example.org");
    assert_eq!(first_sentence("Ends here."), "Ends here");
    assert_eq!(first_sentence("! starts with one"), "");
}

#[test]
fn the_cover_shows_while_the_player_moves_between_zones() {
    let mut app = App::new();
    app.init_resource::<Loading>()
        .init_resource::<Screen>()
        .init_resource::<Time>()
        .add_systems(Startup, spawn)
        .add_systems(Update, show);
    app.update();
    let display = |app: &mut App| {
        app.world_mut()
            .query_filtered::<&Node, With<Cover>>()
            .single(app.world())
            .unwrap()
            .display
    };
    assert_eq!(display(&mut app), Display::None);
    app.world_mut().resource_mut::<Loading>().phase = Phase::Moving(0.0);
    app.update();
    assert_eq!(display(&mut app), Display::Flex);
    app.world_mut().resource_mut::<Loading>().phase = Phase::Clear;
    app.update();
    assert_eq!(display(&mut app), Display::None);
}

#[test]
fn the_cover_waits_for_a_casting_gesture_that_began_with_the_transfer() {
    // Gate's gesture, a second long, began with the transfer: the
    // drawing waits until it ends.
    assert!(waits_for_gesture(0.0, Some((0.0, 1.0))));
    assert!(waits_for_gesture(0.6, Some((0.6, 0.4))));
    assert!(!waits_for_gesture(1.0, Some((1.0, 0.0))));
    // Never longer than its cap, however long the clip.
    assert!(waits_for_gesture(1.4, Some((1.4, 2.0))));
    assert!(!waits_for_gesture(1.5, Some((1.5, 2.0))));
    // A gesture already under way when the transfer began counts too.
    assert!(waits_for_gesture(0.2, Some((0.5, 0.3))));
    // No gesture, or one that began after the transfer, waits for
    // nothing.
    assert!(!waits_for_gesture(0.0, None));
    assert!(!waits_for_gesture(0.5, Some((0.1, 0.9))));
}
