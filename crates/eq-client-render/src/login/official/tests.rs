use super::super::testing::{Fake, Heard, server};
use super::super::{LoginServer, Request, claim, watch};
use super::*;
use crate::texture_cache::{Preference, Toggle};
use bevy::input::keyboard::{Key, KeyboardInput};
use eq_client_core::{
    ClientCommand, WorldEvent,
    servers::{ServerChoice, ServerStatus},
};
use std::{
    fmt::Write as _,
    path::PathBuf,
    sync::{Arc, Mutex},
};

/// Pictures, a template and a backdrop the screens share, each defined
/// outside the screen files, as the installed set defines its own.
const PIECES: &str = r#"<XML>
        <Ui2DAnimation item="A_Plain"><Frames><Texture>pieces.tga</Texture>
            <Location><X>0</X><Y>0</Y></Location><Size><CX>64</CX><CY>16</CY></Size></Frames>
        </Ui2DAnimation>
        <Ui2DAnimation item="A_Dim"><Frames><Texture>pieces.tga</Texture>
            <Location><X>0</X><Y>16</Y></Location><Size><CX>64</CX><CY>16</CY></Size></Frames>
        </Ui2DAnimation>
        <WindowDrawTemplate item="WDT_Box"><Background>box.tga</Background></WindowDrawTemplate>
        <StaticAnimation item="Backdrop">
            <Location><X>0</X><Y>0</Y></Location><Size><CX>640</CX><CY>480</CY></Size>
            <Animation>A_Plain</Animation>
        </StaticAnimation>
    </XML>"#;

/// A button of the test set, in this test's own words.
fn button(item: &str, id: &str, y: u32) -> String {
    format!(
        "<Button item=\"{item}\"><ScreenID>{id}</ScreenID><Text>Skin {item}</Text>\
             <Location><X>40</X><Y>{y}</Y></Location><Size><CX>120</CX><CY>30</CY></Size>\
             <ButtonDrawTemplate><Normal>A_Plain</Normal><Disabled>A_Dim</Disabled>\
             </ButtonDrawTemplate></Button>"
    )
}

/// A label of the test set.
fn label(item: &str, words: &str, y: u32) -> String {
    format!(
        "<Label item=\"{item}\"><Location><X>325</X><Y>{y}</Y></Location>\
             <Size><CX>200</CX><CY>16</CY></Size><Text>{words}</Text>\
             <AlignCenter>true</AlignCenter></Label>"
    )
}

/// A box of text of the test set.
fn edit_box(id: &str, y: u32) -> String {
    format!(
        "<Editbox item=\"{id}Box\"><ScreenID>{id}</ScreenID>\
             <DrawTemplate>WDT_Box</DrawTemplate>\
             <Location><X>325</X><Y>{y}</Y></Location>\
             <Size><CX>200</CX><CY>24</CY></Size></Editbox>"
    )
}

/// The login screen of the test set.
fn connect() -> String {
    let boxes = edit_box("UsernameEdit", 160) + &edit_box("PasswordEdit", 200);
    format!(
        "<XML>{}{}{boxes}{}{}{}{}\
             <Screen item=\"connect\"><Size><CX>640</CX><CY>480</CY></Size>\
             <Pieces>Backdrop</Pieces><Pieces>LOGIN_AccountLabel</Pieces>\
             <Pieces>LOGIN_QuickConnectToLabel</Pieces><Pieces>UsernameEditBox</Pieces>\
             <Pieces>PasswordEditBox</Pieces><Pieces>LOGIN_Connect</Pieces>\
             <Pieces>LOGIN_Quick</Pieces><Pieces>LOGIN_Cancel</Pieces>\
             <Pieces>LOGIN_Chat</Pieces></Screen></XML>",
        label("LOGIN_AccountLabel", "Skin account words", 140),
        label("LOGIN_QuickConnectToLabel", "Sample world", 420),
        button("LOGIN_Connect", "ConnectButton", 240),
        button("LOGIN_Quick", "QuickConnectButton", 280),
        button("LOGIN_Cancel", "CancelButton", 320),
        button("LOGIN_Chat", "ChatButton", 360),
    )
}

/// The list of worlds of the test set.
fn server_select() -> String {
    format!(
        "<XML><Listbox item=\"SERVERSELECT_List\"><ScreenID>ServerList</ScreenID>\
             <DrawTemplate>WDT_Box</DrawTemplate>\
             <Location><X>40</X><Y>60</Y></Location><Size><CX>560</CX><CY>300</CY></Size>\
             <Columns><Width>300</Width><Heading>Skin name heading</Heading></Columns>\
             <Columns><Width>200</Width><Heading>Skin state heading</Heading></Columns>\
             </Listbox>{}{}{}{}{}\
             <Screen item=\"serverselect\"><Size><CX>640</CX><CY>480</CY></Size>\
             <Pieces>Backdrop</Pieces><Pieces>SERVERSELECT_List</Pieces>\
             <Pieces>SERVERSELECT_LastServerLabel</Pieces><Pieces>SERVERSELECT_Play</Pieces>\
             <Pieces>SERVERSELECT_PlayLast</Pieces><Pieces>SERVERSELECT_Exit</Pieces>\
             <Pieces>SERVERSELECT_News</Pieces></Screen></XML>",
        label("SERVERSELECT_LastServerLabel", "Sample last", 380),
        button("SERVERSELECT_Play", "PlayButton", 400),
        button("SERVERSELECT_PlayLast", "PlayLastServerButton", 400),
        button("SERVERSELECT_Exit", "ExitButton", 440),
        button("SERVERSELECT_News", "NewsButton", 440),
    )
}

/// An installation whose default skin has the test login set, or only
/// these of its files.
fn installation(name: &str, files: &[&str]) -> PathBuf {
    let install = std::env::temp_dir().join(format!(
        "eq-client-login-look-{}-{name}",
        std::process::id()
    ));
    let skin = install.join("uifiles").join("default");
    std::fs::create_dir_all(&skin).unwrap();
    let set = [
        ("EQLSUI_Pieces.xml", PIECES.to_owned()),
        (LOGIN.0, connect()),
        (WORLDS.0, server_select()),
    ];
    let mut index = String::from("<XML><Composite>");
    for (file, text) in set.iter().filter(|(file, _)| files.contains(file)) {
        std::fs::write(skin.join(file), text).unwrap();
        write!(index, "<Include>{file}</Include>").unwrap();
    }
    index.push_str("</Composite></XML>");
    std::fs::write(skin.join(LOGIN_SET), index).unwrap();
    install
}

/// Every file of the test set.
const WHOLE: [&str; 3] = ["EQLSUI_Pieces.xml", LOGIN.0, WORLDS.0];

/// An app on this installation, offering these login servers.
fn launch(install: &Path, servers: Vec<LoginServer>) -> (App, Arc<Mutex<Heard>>) {
    let heard = Arc::new(Mutex::new(Heard::default()));
    let fake = Fake {
        servers,
        heard: heard.clone(),
    };
    let mut app = crate::testing::app();
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .eq_directory = Some(install.to_owned());
    app.insert_resource(FrontEnd::new(Box::new(fake)))
        .insert_resource(OnlineState::new(true))
        .insert_resource(crate::online::Updates(std::sync::Mutex::new(None)))
        .init_resource::<Time<Real>>()
        .add_message::<KeyboardInput>()
        .add_message::<AppExit>()
        .add_systems(
            Update,
            (
                claim,
                read,
                (form::form, worlds::worlds),
                login_screen,
                worlds_screen,
                watch,
            )
                .chain(),
        );
    app.update();
    (app, heard)
}

/// The words the screens show.
fn shown(app: &mut App) -> Vec<String> {
    app.world_mut()
        .query::<&Text>()
        .iter(app.world())
        .map(|text| text.0.clone())
        .collect()
}

fn count<T: Component>(app: &mut App) -> usize {
    app.world_mut()
        .query_filtered::<(), With<T>>()
        .iter(app.world())
        .count()
}

/// Whether the control with this action is greyed, and whether this
/// client has nothing for it yet.
fn control<T: Component + PartialEq>(app: &mut App, action: &T) -> (bool, bool) {
    app.world_mut()
        .query::<(&T, Has<skinned::Greyed>, Has<crate::outbox::Needs>)>()
        .iter(app.world())
        .find(|(each, ..)| *each == action)
        .map(|(_, greyed, missing)| (greyed, missing))
        .expect("the screen shows the control")
}

/// Clicks the control with this action, as the player does.
fn press<T: Component + PartialEq>(app: &mut App, action: &T) {
    let pressed = app
        .world_mut()
        .query::<(Entity, &T)>()
        .iter(app.world())
        .find(|(_, each)| *each == action)
        .map(|(entity, _)| entity)
        .expect("the screen shows the control");
    crate::clicks::testing::click(app, pressed);
}

fn type_text(app: &mut App, text: &str) {
    let window = app
        .world_mut()
        .query_filtered::<Entity, With<Window>>()
        .single(app.world())
        .unwrap();
    for character in text.chars() {
        app.world_mut().write_message(KeyboardInput {
            key_code: KeyCode::KeyA,
            logical_key: Key::Character(character.to_string().into()),
            state: bevy::input::ButtonState::Pressed,
            text: Some(character.to_string().into()),
            repeat: false,
            window,
        });
    }
    app.update();
}

fn world(name: &str, status: ServerStatus, players: Option<u32>) -> ServerChoice {
    ServerChoice {
        name: name.into(),
        status,
        players,
        preferred: false,
    }
}

/// The login server lists three worlds, the first of them down.
fn list(app: &mut App) {
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::ServerSelection {
            selection_id: 5,
            servers: vec![
                world("Down", ServerStatus::Down, None),
                world("Busy", ServerStatus::Up, Some(40)),
                world("Quiet", ServerStatus::Up, Some(2)),
            ],
        }],
    );
    app.update();
}

/// What the session was asked since last looked.
fn queue(heard: &Arc<Mutex<Heard>>) -> Vec<ClientCommand> {
    let heard = heard.lock().unwrap();
    std::iter::from_fn(|| heard.sessions[0].1.try_recv().ok()).collect()
}

#[test]
fn the_skins_login_screen_shows_in_place_of_the_clients_own_and_logs_in() {
    let install = installation("login", &WHOLE);
    let (mut app, heard) = launch(&install, vec![server("Example", "remembered")]);
    std::fs::remove_dir_all(&install).unwrap();
    assert!(app.world().resource::<LoginLook>().official());
    assert_eq!(count::<LoginRoot>(&mut app), 1);
    assert_eq!(count::<form::Root>(&mut app), 0);
    // The skin's words, the remembered account, and the login server
    // picker, which is ours.
    let words = shown(&mut app);
    for expected in ["Skin account words", "Skin LOGIN_Connect", "remembered"] {
        assert!(words.iter().any(|text| text == expected), "{expected}");
    }
    assert!(words.iter().any(|text| text == "Example"));
    // Words on one line stand in the middle of their box where the skin says so.
    let world = app.world_mut();
    let boxed = world
        .query::<(&Text, &ChildOf)>()
        .iter(world)
        .find_map(|(text, line)| (text.0 == "Skin account words").then_some(line.parent()))
        .unwrap();
    let boxed = world.get::<Node>(boxed).unwrap();
    assert_eq!(boxed.justify_content, JustifyContent::Center);
    // Quick Connect needs a world remembered here; the login chat is
    // this client's to build yet.
    assert_eq!(
        control(&mut app, &form::Action::QuickConnect),
        (true, false)
    );
    assert_eq!(control(&mut app, &form::Action::Connect), (false, false));
    let chat = app
        .world_mut()
        .query_filtered::<Has<skinned::Greyed>, With<crate::outbox::Needs>>()
        .iter(app.world())
        .collect::<Vec<_>>();
    assert_eq!(chat, [true]);
    // The password shows as stars, never as typed.
    type_text(&mut app, "secret");
    let words = shown(&mut app);
    assert!(words.iter().any(|text| text == "******_"));
    assert!(!words.iter().any(|text| text.contains("secret")));
    press(&mut app, &form::Action::Connect);
    assert_eq!(
        heard.lock().unwrap().connects,
        [(0, "remembered".to_owned(), "secret".to_owned())]
    );
    // Under way, Connect is greyed and Cancel stops the login.
    assert_eq!(control(&mut app, &form::Action::Connect), (true, false));
    press(&mut app, &form::Action::Cancel);
    assert!(!app.world().resource::<FrontEnd>().running());
    assert!(super::super::Worker::finished(
        &heard.lock().unwrap().sessions[0].2
    ));
    assert_eq!(app.world().resource::<Messages<AppExit>>().len(), 0);
    // With none under way, Cancel leaves the game.
    press(&mut app, &form::Action::Cancel);
    assert_ne!(app.world().resource::<Messages<AppExit>>().len(), 0);
}

#[test]
fn the_skins_list_of_worlds_plays_the_highlighted_or_the_last_world() {
    let install = installation("worlds", &WHOLE);
    let mut remembered = server("Example", "someone");
    remembered.world = Some("Busy".into());
    let (mut app, heard) = launch(&install, vec![remembered]);
    std::fs::remove_dir_all(&install).unwrap();
    // The login screen names the world Quick Connect plays on.
    assert!(shown(&mut app).iter().any(|text| text == "Busy"));
    assert_eq!(
        control(&mut app, &form::Action::QuickConnect),
        (false, false)
    );
    app.world_mut().resource_mut::<FrontEnd>().request = Some(Request::Connect);
    app.update();
    list(&mut app);
    assert_eq!(count::<WorldsRoot>(&mut app), 1);
    assert_eq!(count::<LoginRoot>(&mut app), 0);
    assert_eq!(count::<worlds::Root>(&mut app), 0);
    let words = shown(&mut app);
    for expected in ["Skin name heading", "40 players", "Down", "2 players"] {
        assert!(words.iter().any(|text| text == expected), "{expected}");
    }
    // The last world's label names the world, never the skin's sample.
    assert_eq!(words.iter().filter(|text| *text == "Busy").count(), 2);
    assert!(!words.iter().any(|text| text == "Sample last"));
    // News is this client's to build yet.
    assert_eq!(count::<crate::outbox::Needs>(&mut app), 1);
    // A click highlights a world, and the list drawn again keeps its
    // place.
    app.world_mut()
        .query_filtered::<&mut ScrollPosition, With<worlds::Rows>>()
        .single_mut(app.world_mut())
        .unwrap()
        .y = 30.0;
    press(&mut app, &worlds::Action::World(2));
    assert_eq!(app.world().resource::<FrontEnd>().highlighted, Some(2));
    let offset = app
        .world_mut()
        .query_filtered::<&ScrollPosition, With<worlds::Rows>>()
        .single(app.world())
        .unwrap()
        .y;
    assert!((offset - 30.0).abs() < 0.01);
    // Play Last Server plays the remembered world, not the highlighted.
    press(&mut app, &worlds::Action::PlayLast);
    assert_eq!(
        queue(&heard),
        [ClientCommand::SelectServer {
            selection_id: 5,
            index: 1
        }]
    );
    // Asked, Play waits for the answer; Exit goes back to logging in.
    assert_eq!(control(&mut app, &worlds::Action::Play), (true, false));
    press(&mut app, &worlds::Action::Back);
    assert!(!app.world().resource::<FrontEnd>().running());
    assert_eq!(count::<WorldsRoot>(&mut app), 0);
    assert_eq!(count::<LoginRoot>(&mut app), 1);
}

#[test]
fn file_progress_draws_on_both_login_screens_and_clears_when_the_session_stops() {
    let install = installation("file-progress", &WHOLE);
    let (mut app, heard) = launch(&install, vec![server("Example", "remembered")]);
    std::fs::remove_dir_all(&install).unwrap();
    app.world_mut().resource_mut::<FrontEnd>().request = Some(Request::Connect);
    app.update();
    app.world_mut().resource_mut::<OnlineState>().checking_files = Some((1, 3, 123));
    app.update();
    app.update();
    assert!(
        shown(&mut app)
            .iter()
            .any(|text| { text == "Checking client files: 1/3 | 123 bytes read | Escape: stop" })
    );
    // The installed world list uses the same progress and can still go back.
    list(&mut app);
    // Let the highlighted row settle before a press/release pair; a
    // redrawn control correctly cancels a click begun on its old entity.
    app.update();
    assert!(
        shown(&mut app)
            .iter()
            .any(|text| { text == "Checking client files: 1/3 | 123 bytes read | Escape: back" })
    );
    press(&mut app, &worlds::Action::Back);
    app.update();
    assert!(!app.world().resource::<FrontEnd>().running());
    assert!(super::super::Worker::finished(
        &heard.lock().unwrap().sessions[0].2
    ));
    assert!(
        !shown(&mut app)
            .iter()
            .any(|text| text.contains("Checking client files"))
    );
    // New login resets the attached producer's progress, even if its old
    // value remained when the previous worker was cancelled.
    app.world_mut().resource_mut::<FrontEnd>().request = Some(Request::Connect);
    app.update();
    app.update();
    assert!(app.world().resource::<FrontEnd>().running());
    assert_eq!(app.world().resource::<OnlineState>().checking_files, None);
    assert!(
        !shown(&mut app)
            .iter()
            .any(|text| text.contains("Checking client files"))
    );
    // Completion clears progress without ending an otherwise active login.
    app.world_mut().resource_mut::<OnlineState>().checking_files = Some((2, 3, 456));
    app.update();
    app.update();
    app.world_mut().resource_mut::<OnlineState>().checking_files = None;
    app.update();
    app.update();
    assert!(
        shown(&mut app)
            .iter()
            .any(|text| text == "Logging in... | Escape: stop")
    );
    assert!(app.world().resource::<FrontEnd>().running());
    assert_eq!(
        app.world()
            .resource::<FrontEnd>()
            .screen(app.world().resource::<OnlineState>()),
        Showing::Login
    );
}

#[test]
fn quick_connect_plays_on_the_remembered_world_once_the_list_shows_it() {
    let install = installation("quick", &WHOLE);
    let mut remembered = server("Example", "someone");
    remembered.world = Some("Busy".into());
    let (mut app, heard) = launch(&install, vec![remembered]);
    std::fs::remove_dir_all(&install).unwrap();
    type_text(&mut app, "secret");
    press(&mut app, &form::Action::QuickConnect);
    assert_eq!(heard.lock().unwrap().connects.len(), 1);
    list(&mut app);
    app.update();
    assert_eq!(
        queue(&heard),
        [ClientCommand::SelectServer {
            selection_id: 5,
            index: 1
        }]
    );
    // A plain Connect leaves the choice to the player.
    let mut again = server("Example", "someone");
    again.world = Some("Busy".into());
    let install = installation("plain", &WHOLE);
    let (mut app, heard) = launch(&install, vec![again]);
    std::fs::remove_dir_all(&install).unwrap();
    type_text(&mut app, "secret");
    press(&mut app, &form::Action::Connect);
    list(&mut app);
    app.update();
    assert_eq!(queue(&heard), []);
    assert_eq!(app.world().resource::<FrontEnd>().highlighted, Some(1));
}

#[test]
fn without_both_of_the_skins_screens_the_clients_own_windows_show() {
    for (name, files) in [
        ("none", &[][..]),
        ("half", &["EQLSUI_Pieces.xml", LOGIN.0][..]),
    ] {
        let install = installation(name, files);
        let (mut app, _) = launch(&install, vec![server("Example", "remembered")]);
        std::fs::remove_dir_all(&install).unwrap();
        assert!(!app.world().resource::<LoginLook>().official(), "{name}");
        assert_eq!(count::<LoginRoot>(&mut app), 0, "{name}");
        assert_eq!(count::<form::Root>(&mut app), 1, "{name}");
    }
}

#[test]
fn the_picker_sits_above_the_screen_where_the_window_has_room_for_it() {
    let above = Area { y: -37.0, ..PICKER };
    // A 1080-row window leaves 300 rows above a 480-row screen.
    assert_eq!(picker_place(Some(1080.0), 480.0), above);
    // Its name, itself and the gap take 55 rows.
    assert_eq!(picker_place(Some(590.0), 480.0), above);
    assert_eq!(picker_place(Some(589.0), 480.0), PICKER);
    assert_eq!(picker_place(Some(480.0), 480.0), PICKER);
    // With no window to measure, it stays inside.
    assert_eq!(picker_place(None, 480.0), PICKER);
}

#[test]
fn the_picker_moves_inside_the_screen_in_a_window_too_short_for_it_above() {
    let install = installation("picker", &WHOLE);
    let (mut app, _) = launch(&install, vec![server("Example", "remembered")]);
    std::fs::remove_dir_all(&install).unwrap();
    // Where the picker's top is, from the screen's top left.
    let top = |app: &mut App| {
        let mut pickers = app.world_mut().query::<(&form::Action, &Node)>();
        let tops = pickers
            .iter(app.world())
            .filter(|(action, _)| **action == form::Action::NextServer)
            .map(|(_, node)| node.top)
            .collect::<Vec<_>>();
        assert_eq!(tops.len(), 1, "one picker");
        tops[0]
    };
    let resize = |app: &mut App, height: f32| {
        let mut windows = app.world_mut().query::<&mut Window>();
        let mut window = windows.single_mut(app.world_mut()).unwrap();
        window.resolution.set(1280.0, height);
        app.update();
    };
    // The tests' window, 720 rows tall, has room above the screen.
    assert_eq!(top(&mut app), px(-37.0));
    assert!(shown(&mut app).iter().any(|text| text == "Login server"));
    // A short window draws the screen again with the picker inside, and
    // a tall one draws it above again.
    resize(&mut app, 480.0);
    assert_eq!(top(&mut app), px(100.0));
    assert_eq!(count::<LoginRoot>(&mut app), 1);
    resize(&mut app, 1080.0);
    assert_eq!(top(&mut app), px(-37.0));
    assert_eq!(count::<LoginRoot>(&mut app), 1);
}

/// The test set, with its login screen on a made-up picture laid out as the
/// original's, cut in six as the original's is, and a line of words on the
/// half the form is not on.
fn pictured(name: &str) -> PathBuf {
    let install = installation(name, &WHOLE);
    let skin = install.join("uifiles").join("default");
    let mut pieces = PIECES.replace("</XML>", "");
    let mut names = String::new();
    for (number, ([x, y, width, height], tile)) in panel::testing::tiles(&panel::testing::picture())
        .into_iter()
        .enumerate()
    {
        tile.save(skin.join(format!("tile{number}.tga"))).unwrap();
        write!(
            pieces,
            "<Ui2DAnimation item=\"A_Tile{number}\"><Frames><Texture>tile{number}.tga</Texture>\
             <Location><X>0</X><Y>0</Y></Location><Size><CX>{width}</CX><CY>{height}</CY></Size>\
             </Frames></Ui2DAnimation><StaticAnimation item=\"Tile{number}\">\
             <Location><X>{x}</X><Y>{y}</Y></Location><Size><CX>{width}</CX><CY>{height}</CY>\
             </Size><Animation>A_Tile{number}</Animation></StaticAnimation>"
        )
        .unwrap();
        write!(names, "<Pieces>Tile{number}</Pieces>").unwrap();
    }
    pieces.push_str(
        "<Label item=\"Mark\"><Location><X>25</X><Y>400</Y></Location>\
         <Size><CX>200</CX><CY>32</CY></Size><Text>Skin trademark words</Text></Label></XML>",
    );
    let backdrop = "<Pieces>Backdrop</Pieces>";
    let login = connect()
        .replace("<X>40</X>", "<X>325</X>")
        .replace(backdrop, &format!("{names}<Pieces>Mark</Pieces>"));
    let list = server_select().replace(backdrop, &names);
    for (file, text) in [
        ("EQLSUI_Pieces.xml", pieces),
        (LOGIN.0, login),
        (WORLDS.0, list),
    ] {
        std::fs::write(skin.join(file), text).unwrap();
    }
    install
}

fn show_scene(app: &mut App, shown: bool) {
    app.insert_resource(LoginScene::for_tests(shown));
    app.update();
}

/// The colour behind the screen with this root.
fn behind<T: Component>(app: &mut App) -> Color {
    app.world_mut()
        .query_filtered::<&BackgroundColor, With<T>>()
        .single(app.world())
        .unwrap()
        .0
}

/// How many pictures are drawn at this size.
fn pictures(app: &mut App, width: f32, height: f32) -> usize {
    app.world_mut()
        .query_filtered::<&Node, With<ImageNode>>()
        .iter(app.world())
        .filter(|node| (node.width, node.height) == (px(width), px(height)))
        .count()
}

#[test]
fn over_the_scene_the_soft_form_keeps_what_is_typed_and_every_control() {
    let install = pictured("scene");
    let (mut app, heard) = launch(&install, vec![server("Example", "remembered")]);
    std::fs::remove_dir_all(&install).unwrap();
    assert_eq!(behind::<LoginRoot>(&mut app), Color::BLACK);
    assert_eq!(pictures(&mut app, 256.0, 256.0), 2);
    type_text(&mut app, "sec");
    show_scene(&mut app, true);
    // The logo with its shadow stands for the skin's six pictures.
    assert_eq!(count::<LoginRoot>(&mut app), 1);
    assert_eq!(behind::<LoginRoot>(&mut app), Color::NONE);
    assert_eq!(pictures(&mut app, 256.0, 256.0), 0);
    let screens = app.world().resource::<LoginLook>().current.clone();
    let (_, logo) = screens.as_ref().unwrap().logo.as_ref().unwrap();
    let (wide, high) = (logo.width, logo.height);
    assert_eq!(pictures(&mut app, wide, high), 1);
    type_text(&mut app, "ret");
    let words = shown(&mut app);
    for expected in [
        "Skin account words",
        "Skin trademark words",
        "Skin LOGIN_Connect",
        "Login server",
        "Example",
        "remembered",
        "******_",
    ] {
        let times = words.iter().filter(|text| *text == expected).count();
        assert_eq!(times, 1, "{expected}");
    }
    // The scene goes and comes back without a word lost.
    show_scene(&mut app, false);
    assert_eq!(behind::<LoginRoot>(&mut app), Color::BLACK);
    assert!(shown(&mut app).iter().any(|text| text == "******_"));
    show_scene(&mut app, true);
    press(&mut app, &form::Action::Connect);
    assert_eq!(
        heard.lock().unwrap().connects,
        [(0, "remembered".to_owned(), "secret".to_owned())]
    );
    // The list of worlds draws in the middle, with the scene round it.
    list(&mut app);
    assert_eq!(behind::<WorldsRoot>(&mut app), Color::NONE);
    assert_eq!(pictures(&mut app, 640.0, 480.0), 1);
    show_scene(&mut app, false);
    assert_eq!(behind::<WorldsRoot>(&mut app), Color::BLACK);
    assert_eq!(pictures(&mut app, 640.0, 480.0), 0);
}

#[test]
fn a_skin_with_no_logo_takes_another_skins_or_stands_without_one() {
    // The skin's own pictures are blank, as some installations' are.
    let install = pictured("blank");
    let skins = install.join("uifiles");
    let other = skins.join("velious");
    std::fs::create_dir_all(&other).unwrap();
    for number in 0..6 {
        let file = format!("tile{number}.tga");
        std::fs::copy(skins.join("default").join(&file), other.join(&file)).unwrap();
        let blank = image::RgbaImage::new(256, 256);
        blank.save(skins.join("default").join(&file)).unwrap();
    }
    let logo = |install: &Path| {
        let screens = load(install, "default", &mut Assets::default()).unwrap();
        screens.logo.as_ref().map(|(_, area)| *area)
    };
    let area = logo(&install).unwrap();
    assert_eq!((area.x, area.y), (270.0, 10.0));
    std::fs::remove_dir_all(&other).unwrap();
    assert_eq!(logo(&install), None);
    let (mut app, _) = launch(&install, vec![server("Example", "remembered")]);
    std::fs::remove_dir_all(&install).unwrap();
    show_scene(&mut app, true);
    assert_eq!(behind::<LoginRoot>(&mut app), Color::NONE);
    assert!(
        shown(&mut app)
            .iter()
            .any(|text| text == "Skin LOGIN_Connect")
    );
}

#[test]
fn a_login_server_not_set_up_says_so_in_words_that_fit() {
    let install = pictured("unset");
    let mut unset = server("Example", "remembered");
    let reason = "Names no login server yet: set its host in a very long folder's file";
    unset.availability = Availability::Unavailable(reason.to_owned());
    let (mut app, _) = launch(&install, vec![unset]);
    std::fs::remove_dir_all(&install).unwrap();
    for scene in [false, true] {
        show_scene(&mut app, scene);
        let words = shown(&mut app);
        assert!(
            words
                .iter()
                .any(|text| text.starts_with("This login server isn't set up"))
        );
        assert!(!words.iter().any(|text| text == reason));
    }
}

#[test]
fn the_clients_own_login_window_stands_at_the_right_over_the_scene() {
    let install = installation("own", &[]);
    let (mut app, _) = launch(&install, vec![server("Example", "remembered")]);
    std::fs::remove_dir_all(&install).unwrap();
    let side = |app: &mut App| {
        let mut roots = app.world_mut().query_filtered::<&Node, With<form::Root>>();
        roots.single(app.world()).unwrap().justify_content
    };
    assert_eq!(side(&mut app), JustifyContent::Center);
    show_scene(&mut app, true);
    assert_eq!(side(&mut app), JustifyContent::FlexEnd);
    assert_eq!(behind::<form::Root>(&mut app), Color::NONE);
}

/// Both layouts use a single, shared press target for the box and its words.
fn cache_button(app: &mut App, enabled: bool) -> Entity {
    assert_eq!(app.world().resource::<Preference>().enabled(), enabled);
    let words = shown(app);
    for expected in ["Cache zone textures", "0 MiB used"] {
        assert_eq!(words.iter().filter(|word| *word == expected).count(), 1);
    }
    assert_eq!(words.iter().any(|word| word == "X"), enabled);
    let button = app
        .world_mut()
        .query_filtered::<Entity, (With<Toggle>, With<Button>)>()
        .single(app.world())
        .unwrap();
    assert!(app.world().get::<crate::clicks::OnPress>(button).is_none());
    button
}

fn offer_cache(app: &mut App) {
    assert_eq!(count::<Toggle>(app), 0);
    app.insert_resource(Preference::for_test(false))
        .add_systems(Update, crate::texture_cache::press.before(form::form));
    app.update();
}

fn offer_batch(app: &mut App, install: &Path) {
    app.insert_resource(NavmeshPrebuild::installed(
        install.to_owned(),
        install.to_owned(),
        eq_client_assets::ui::InstalledClient::Titanium,
    ));
    app.update();
}

#[test]
fn cache_zone_textures_toggles_only_on_release_with_or_without_the_batch() {
    use crate::clicks::testing::{click, press, release};
    for (name, files) in [("cache-own", &[][..]), ("cache-skin", &WHOLE[..])] {
        let install = installation(name, files);
        let (mut app, heard) = launch(&install, vec![server("Example", "remembered")]);
        offer_cache(&mut app);
        assert_eq!(count::<navmesh_prebuild::Toggle>(&mut app), 0);
        let button = cache_button(&mut app, false);
        press(&mut app, Some(button));
        assert_eq!(cache_button(&mut app, false), button);
        release(&mut app, None);
        assert_eq!(cache_button(&mut app, false), button);
        click(&mut app, button);
        cache_button(&mut app, true);
        offer_batch(&mut app, &install);
        show_scene(&mut app, true);
        assert_eq!(count::<navmesh_prebuild::Toggle>(&mut app), 1);
        let checked = cache_button(&mut app, true);
        click(&mut app, checked);
        cache_button(&mut app, false);
        assert_eq!(heard.lock().unwrap().connects.len(), 0);
        std::fs::remove_dir_all(&install).unwrap();
    }
}

fn cache_place(app: &mut App, width: f32, height: f32) -> Node {
    let mut windows = app.world_mut().query::<&mut Window>();
    windows
        .single_mut(app.world_mut())
        .unwrap()
        .resolution
        .set(width, height);
    app.update();
    let button = cache_button(app, false);
    app.world().get::<Node>(button).unwrap().clone()
}

#[test]
fn cache_zone_textures_moves_with_the_footer_even_when_the_picker_does_not() {
    let install = pictured("cache-position");
    let (mut app, _) = launch(&install, vec![server("Example", "remembered")]);
    offer_batch(&mut app, &install);
    offer_cache(&mut app);
    let slot = |app: &mut App| {
        let mut nav = app
            .world_mut()
            .query_filtered::<&Node, With<navmesh_prebuild::Toggle>>();
        let button = nav.single(app.world()).unwrap();
        (button.left, button.top)
    };
    // The picker stays outside from 590 rows up. The footer needs 70 rows
    // below the art, so it must move independently between 619 and 620.
    for (width, height) in [
        (640.0, 480.0),
        (800.0, 619.0),
        (800.0, 620.0),
        (800.0, 600.0),
    ] {
        let cache = cache_place(&mut app, width, height);
        let (left, top) = if height < 620.0 {
            (20.0, 330.0)
        } else {
            (0.0, 486.0)
        };
        assert_eq!(slot(&mut app), (px(left), px(top)));
        assert_eq!((cache.left, cache.top), (px(left), px(top + 44.0)));
        assert_eq!((cache.width, cache.height), (px(300), px(20)));
        assert!(left + 300.0 < LOGIN_STATUS.x);
        assert!(top + 64.0 < 400.0 || top + 64.0 <= height.midpoint(SIZE.1));
    }
    show_scene(&mut app, true);
    let side = cache_place(&mut app, 800.0, 600.0);
    assert_eq!(side.justify_content, JustifyContent::Center);
    assert_eq!(side.left, px(382));
    let Val::Px(top) = side.top else {
        panic!("expected a positioned row")
    };
    assert!(top > 500.0 && top + CACHE_HEIGHT <= 600.0);
    app.world_mut().remove_resource::<NavmeshPrebuild>();
    let alone = cache_place(&mut app, 800.0, 600.0);
    assert_eq!(alone.top, px(top - 10.0));
    // A second skin's own login set can replace the first without losing
    // the option or picking up a second copy of it.
    let skins = install.join("uifiles");
    let other = skins.join("velious");
    std::fs::create_dir_all(&other).unwrap();
    for file in [LOGIN_SET, LOGIN.0, WORLDS.0, "EQLSUI_Pieces.xml"] {
        let content = std::fs::read_to_string(skins.join("default").join(file)).unwrap();
        std::fs::write(
            other.join(file),
            content.replace("Skin account words", "Other account"),
        )
        .unwrap();
    }
    app.world_mut().resource_mut::<crate::skin::UiSkin>().0 = "velious".into();
    let small = cache_place(&mut app, 640.0, 480.0);
    assert_eq!((small.left, small.top), (px(20), px(330)));
    assert!(shown(&mut app).iter().any(|word| word == "Other account"));
    std::fs::remove_dir_all(&install).unwrap();
}
