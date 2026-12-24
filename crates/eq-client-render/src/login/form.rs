//! The login screen's keys and presses, and the client's own login window:
//! the login servers to choose from, the account and password boxes,
//! Connect and Quit, and a line saying what is happening. Tab moves between
//! the boxes, Enter connects, and Escape stops a login under way, or with
//! none quits the game, as Quit does (6.601). Where the
//! installation has its own login screen, that shows instead
//! ([`super::official`]), and its controls do what this window's do.
use super::{Availability, Connected, Field, FrontEnd, Link, Lit, Request, Screen, Tools};
use crate::controls_base::Button;
use crate::navmesh_prebuild;
use crate::{online::OnlineState, theme, theme::Size};
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::prelude::*;

/// The longest account or password the boxes take.
const LONGEST: usize = 64;

/// The window's root.
#[derive(Component)]
pub(crate) struct Root;

/// What a control of the window does.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    /// Chooses a login server, by its place.
    Server(usize),
    /// Types in the account box.
    Account,
    /// Types in the password box.
    Password,
    /// Logs in.
    Connect,
    /// Logs in, then plays on the world last played on this login server
    /// as soon as the list shows it taking players.
    QuickConnect,
    /// Chooses the next login server.
    NextServer,
    /// Stops a login under way; with none, leaves the game.
    Cancel,
    /// Leaves the game.
    Quit,
}

/// What the player asked of the idle login screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    /// Nothing that logs in.
    Nothing,
    /// To log in.
    Connect,
    /// To log in and play on the world last played on.
    QuickConnect,
}

/// Takes the player's typing and presses while the login screen shows, and
/// draws the window again when what it shows changes.
#[allow(clippy::too_many_arguments)]
pub(crate) fn form(
    mut commands: Commands,
    (mut front, mut online, mut link): (ResMut<FrontEnd>, ResMut<OnlineState>, Link),
    keys: crate::keys::Keys,
    mut typed: MessageReader<KeyboardInput>,
    buttons: crate::clicks::Clicks<Action>,
    (roots, backdrop): (Query<Entity, With<Root>>, super::Backdrop),
    tools: Tools,
    mut previous: Local<String>,
    (escape, mut exit): (Res<crate::escape::Escape>, MessageWriter<AppExit>),
) {
    let visible = front.has_login() && front.screen(&online) == Screen::Login;
    let official = backdrop.official();
    let typing: Vec<_> = typed.read().filter(|key| key.state.is_pressed()).collect();
    let skip_input = front.skip_form_input;
    if skip_input {
        front.skip_form_input = false;
    }
    if visible && !skip_input && !keys.editing_script() {
        let pressed = buttons.iter().copied().collect::<Vec<_>>();
        let cancel = pressed.contains(&Action::Cancel);
        // Escape on the idle screen quits as Cancel does there (6.601).
        let escape_quits = *escape == crate::escape::Escape::Quit && !front.running();
        if pressed.contains(&Action::Quit) || (cancel && !front.running()) || escape_quits {
            exit.write(AppExit::Success);
        }
        if front.running() {
            // A login under way: Escape or Cancel stops it.
            if cancel || *escape == crate::escape::Escape::Back {
                front.end(None, &mut link);
            }
        } else {
            let connected = match take(&mut front, &pressed, &typing, &keys.input) {
                Asked::Nothing => Connected::No,
                Asked::Connect => front.connect(&mut online, &mut link),
                Asked::QuickConnect => front.quick_connect(&mut online, &mut link),
            };
            if connected == Connected::Reopened {
                exit.write(AppExit::Success);
            }
        }
    }
    let signature = format!(
        "{visible}:{official}:{}:{}:{}",
        backdrop.scene(),
        appearance(&front),
        tools.appearance()
    );
    if *previous == signature {
        return;
    }
    *previous = signature;
    for root in &roots {
        commands.entity(root).despawn();
    }
    if visible && !official {
        spawn(&mut commands, &front, &tools, backdrop.scene());
    }
}

/// What the login screen shows of the front end, which draws it again when
/// it changes.
pub(super) fn appearance(front: &FrontEnd) -> String {
    format!(
        "{}:{}:{}:{}:{:?}:{}:{:?}:{:?}",
        front.running(),
        front.chosen,
        front.account,
        front.password.chars().count(),
        front.field,
        front.status,
        front.checking_files,
        front
            .servers
            .iter()
            .map(|server| (&server.name, &server.world, &server.availability))
            .collect::<Vec<_>>(),
    )
}

/// Applies the idle login screen's presses and typing; says whether the
/// player asked to log in.
fn take(
    front: &mut FrontEnd,
    pressed: &[Action],
    typing: &[&KeyboardInput],
    input: &ButtonInput<KeyCode>,
) -> Asked {
    let mut asked = if front.request.take() == Some(Request::Connect) {
        Asked::Connect
    } else {
        Asked::Nothing
    };
    for action in pressed {
        match action {
            Action::Server(index) => front.choose(*index),
            Action::NextServer if !front.servers.is_empty() => {
                front.choose((front.chosen + 1) % front.servers.len());
            }
            Action::Account => front.field = Field::Account,
            Action::Password => front.field = Field::Password,
            Action::Connect => asked = Asked::Connect,
            Action::QuickConnect => asked = Asked::QuickConnect,
            Action::NextServer | Action::Cancel | Action::Quit => (),
        }
    }
    if input.just_pressed(KeyCode::Escape) {
        front.field = Field::None;
    }
    let count = front.servers.len();
    if count != 0 && front.field == Field::None {
        if input.just_pressed(KeyCode::ArrowDown) {
            front.choose((front.chosen + 1) % count);
        } else if input.just_pressed(KeyCode::ArrowUp) {
            front.choose((front.chosen + count - 1) % count);
        }
    }
    // Several keys can fall into one frame, and each counts where it came: a
    // password manager may send the account, Tab, the password and Enter at
    // once. A press that another field took back is no longer just pressed.
    for key in typing {
        let pressed = !key.repeat && input.just_pressed(key.key_code);
        if pressed && key.key_code == KeyCode::Tab {
            front.field = match front.field {
                Field::Account => Field::Password,
                Field::Password | Field::None => Field::Account,
            };
            continue;
        }
        if pressed && matches!(key.key_code, KeyCode::Enter | KeyCode::NumpadEnter) {
            if asked == Asked::Nothing {
                asked = Asked::Connect;
            }
            break;
        }
        let field = match front.field {
            Field::Account => &mut front.account,
            Field::Password => &mut *front.password,
            Field::None => continue,
        };
        if key.logical_key == Key::Backspace {
            field.pop();
            continue;
        }
        // A box types what the key types, as the window reports it; the
        // space bar is a named key, not a character.
        let Some(text) = key.text.as_deref() else {
            continue;
        };
        // Room for the longest at the first character, so that the box never
        // moves a password and leaves a copy behind.
        if field.is_empty() {
            field.reserve(LONGEST * 4);
        }
        for character in text.chars().filter(|c| !c.is_control()) {
            if field.chars().count() < LONGEST {
                field.push(character);
            }
        }
    }
    asked
}

/// Draws the window: the login servers, the boxes, the buttons and the
/// line under them, with the navmesh batch's button and line where it is
/// offered; at the window's right over the live scene.
fn spawn(commands: &mut Commands, front: &FrontEnd, tools: &Tools, scene: bool) {
    let logging_in = front.running();
    let prebuild = tools.prebuild.as_deref();
    super::cover_or_scene(commands, Root, scene).with_children(|root| {
        root.spawn(super::panel()).with_children(|panel| {
            theme::label(panel, "LOGIN", Size::Display);
            theme::label(panel, "Login server", Size::Label);
            for (index, server) in front.servers.iter().enumerate() {
                let note = match &server.availability {
                    Availability::Here => String::new(),
                    Availability::Reopens(folder) => {
                        format!("Opens the client again with its installation, {folder}, named in login-servers.txt")
                    }
                    Availability::Unavailable(reason) => reason.clone(),
                };
                let usable =
                    !logging_in && !matches!(server.availability, Availability::Unavailable(_));
                let mut row = super::lit_button(
                    panel,
                    Action::Server(index),
                    &server.name,
                    Lit {
                        usable,
                        on: index == front.chosen,
                    },
                );
                if !note.is_empty() {
                    row.insert(crate::tooltip::Tooltip(note));
                }
            }
            field(
                panel,
                Action::Account,
                "Account",
                &front.account,
                front.field == Field::Account,
                logging_in,
            );
            let stars = "*".repeat(front.password.chars().count());
            field(
                panel,
                Action::Password,
                "Password",
                &stars,
                front.field == Field::Password,
                logging_in,
            );
            panel
                .spawn(Node {
                    column_gap: px(10),
                    ..default()
                })
                .with_children(|buttons| {
                    let usable = !logging_in
                        && front.chosen().is_some_and(|server| {
                            !matches!(server.availability, Availability::Unavailable(_))
                        });
                    super::lit_button(
                        buttons,
                        Action::Connect,
                        "Connect",
                        Lit { usable, on: false },
                    );
                    super::lit_button(
                        buttons,
                        Action::Quit,
                        "Quit",
                        Lit {
                            usable: true,
                            on: false,
                        },
                    );
                    if let Some(prebuild) = prebuild {
                        super::lit_button(
                            buttons,
                            navmesh_prebuild::Toggle,
                            prebuild.label(),
                            Lit {
                                usable: prebuild.usable(),
                                on: false,
                            },
                        );
                    }
                });
            panel.spawn(theme::text(guidance(front), Size::Label, theme::INK));
            if let Some(prebuild) = prebuild {
                panel.spawn(theme::text(prebuild.line(), Size::Label, theme::INK));
            }
            tools.cache_row(panel, Node::default());
        });
    });
}

/// A box the player types in, under its name.
fn field(
    panel: &mut ChildSpawnerCommands,
    action: Action,
    name: &str,
    shown: &str,
    focused: bool,
    locked: bool,
) {
    theme::label(panel, name, Size::Label);
    panel
        .spawn((
            Button,
            action,
            crate::inventory::cursor::TextCursor,
            // A box takes the typing as the press begins.
            crate::clicks::OnPress,
            Node {
                padding: UiRect::axes(px(8), px(6)),
                min_height: px(30),
                border: UiRect::all(px(1)),
                ..default()
            },
            BackgroundColor(theme::INSET),
            BorderColor::all(if focused && !locked {
                theme::FOCUS
            } else {
                theme::EDGE
            }),
        ))
        .with_child(theme::text(
            if focused && !locked {
                format!("{shown}_")
            } else {
                shown.to_owned()
            },
            Size::Large,
            if locked {
                theme::INK_DIM
            } else {
                theme::INK_BRIGHT
            },
        ));
}

/// The line under the buttons: what is happening, why the last login
/// ended, what Connect does on this login server, or how to use the window.
pub(super) fn guidance(front: &FrontEnd) -> String {
    if let Some((completed, total, bytes)) = front.checking_files {
        return format!(
            "Checking client files: {completed}/{total} | {bytes} bytes read | Escape: stop"
        );
    }
    if front.running() {
        return "Logging in... | Escape: stop".to_owned();
    }
    if !front.status.is_empty() {
        return front.status.clone();
    }
    match front.chosen().map(|server| &server.availability) {
        Some(Availability::Reopens(folder)) => reopens(folder),
        Some(Availability::Unavailable(reason)) => reason.clone(),
        _ => "Tab: next box | Enter: connect".to_owned(),
    }
}

/// What Connect does on a login server whose installation is another
/// folder, as the player reads it.
pub(super) fn reopens(folder: &str) -> String {
    format!("Connect opens the client again with {folder}")
}

#[cfg(test)]
mod tests {
    use super::super::testing::{Fake, Heard, server};
    use super::*;
    use bevy::input::{ButtonState, keyboard::NativeKey};
    use std::sync::{Arc, Mutex};

    fn app(servers: Vec<super::super::LoginServer>) -> (App, Arc<Mutex<Heard>>) {
        let heard = Arc::new(Mutex::new(Heard::default()));
        let fake = Fake {
            servers,
            heard: heard.clone(),
        };
        let mut app = App::new();
        crate::keys::testing::install(&mut app);
        app.insert_resource(FrontEnd::new(Box::new(fake)))
            .insert_resource(OnlineState::new(true))
            .insert_resource(crate::online::Updates(std::sync::Mutex::new(None)))
            .insert_resource(crate::outbox::Outbox::new(None))
            .init_resource::<ButtonInput<KeyCode>>()
            .add_message::<KeyboardInput>()
            .add_message::<AppExit>()
            .add_systems(
                Update,
                (super::super::claim, form, super::super::watch).chain(),
            );
        super::super::testing::front_end_input(&mut app);
        app.world_mut().spawn((
            Window {
                focused: true,
                ..default()
            },
            bevy::window::PrimaryWindow,
        ));
        (app, heard)
    }

    /// What the window reports as a key goes down, or repeats while held.
    fn down(
        key_code: KeyCode,
        logical_key: Key,
        text: Option<char>,
        repeat: bool,
    ) -> KeyboardInput {
        KeyboardInput {
            key_code,
            logical_key,
            state: ButtonState::Pressed,
            text: text.map(|text| text.to_string().into()),
            repeat,
            window: Entity::PLACEHOLDER,
        }
    }

    /// A key goes down and up again.
    fn strike(app: &mut App, key: KeyboardInput) {
        let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        input.press(key.key_code);
        input.release(key.key_code);
        app.world_mut().write_message(key.clone());
        app.world_mut().write_message(KeyboardInput {
            state: ButtonState::Released,
            text: None,
            ..key
        });
    }

    /// Runs a frame, after which no press is fresh.
    fn frame(app: &mut App) {
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
    }

    /// Types a text within one frame, Tab and Enter among it.
    fn type_text(app: &mut App, text: &str) {
        for character in text.chars() {
            let (key_code, logical_key) = match character {
                '\t' => (KeyCode::Tab, Key::Tab),
                '\r' => (KeyCode::Enter, Key::Enter),
                // The window reports the space bar as a named key.
                ' ' => (KeyCode::Space, Key::Space),
                _ => (KeyCode::KeyA, Key::Character(character.to_string().into())),
            };
            strike(app, down(key_code, logical_key, Some(character), false));
        }
        frame(app);
    }

    fn press(app: &mut App, key: KeyCode) {
        let name = Key::Unidentified(NativeKey::Unidentified);
        strike(app, down(key, name, None, false));
        frame(app);
    }

    #[test]
    fn the_keys_of_one_frame_count_in_the_order_they_came() {
        // As a password manager may type them: all at once, or with the
        // frames between them anywhere. Nothing takes what follows Enter.
        for parts in [&["name\tse cret\rmore"][..], &["na", "me\tse c", "ret\r"]] {
            let (mut app, heard) = app(vec![server("Example", "")]);
            app.update();
            for part in parts {
                type_text(&mut app, part);
            }
            assert_eq!(
                heard.lock().unwrap().connects,
                [(0, "name".to_owned(), "se cret".to_owned())]
            );
        }
        // Tab held down moves on once, and one that another field took back
        // doesn't.
        let (mut app, _) = app(vec![server("Example", "")]);
        app.update();
        let tab = |repeat| down(KeyCode::Tab, Key::Tab, Some('\t'), repeat);
        strike(&mut app, tab(false));
        app.world_mut().write_message(tab(true));
        frame(&mut app);
        assert_eq!(app.world().resource::<FrontEnd>().field, Field::Password);
        app.world_mut().write_message(tab(false));
        frame(&mut app);
        assert_eq!(app.world().resource::<FrontEnd>().field, Field::Password);
    }

    #[test]
    fn the_login_screen_types_the_password_hidden_and_hands_it_over_once() {
        let (mut app, heard) = app(vec![server("Example", "remembered")]);
        app.update();
        // The remembered account fills its box, and the password box waits;
        // what is typed there is the login screen's alone.
        assert_eq!(app.world().resource::<FrontEnd>().field, Field::Password);
        assert!(
            app.world()
                .resource::<crate::keys::Typing>()
                .has(crate::keys::Holder::Login)
        );
        type_text(&mut app, "se cret");
        let shown: Vec<String> = app
            .world_mut()
            .query::<&Text>()
            .iter(app.world())
            .map(|text| text.0.clone())
            .collect();
        assert!(shown.iter().any(|text| text == "*******_"));
        assert!(!shown.iter().any(|text| text.contains("cret")));
        press(&mut app, KeyCode::Enter);
        let front = app.world().resource::<FrontEnd>();
        assert!(front.running());
        assert_eq!(front.password.as_str(), "");
        assert_eq!(
            heard.lock().unwrap().connects,
            [(0, "remembered".to_owned(), "se cret".to_owned())]
        );
        // The window shows the login under way and takes no more typing.
        type_text(&mut app, "more");
        assert_eq!(heard.lock().unwrap().connects.len(), 1);
        assert_eq!(app.world().resource::<FrontEnd>().password.as_str(), "");
    }

    #[test]
    fn escape_stops_a_login_under_way_first_and_on_the_idle_screen_quits() {
        let (mut app, heard) = app(vec![server("Example", "remembered")]);
        app.update();
        // Logging in, Escape stops it and the login screen waits again.
        app.world_mut().resource_mut::<FrontEnd>().request = Some(Request::Connect);
        app.update();
        assert!(app.world().resource::<FrontEnd>().running());
        press(&mut app, KeyCode::Escape);
        let front = app.world().resource::<FrontEnd>();
        assert!(!front.running());
        assert_eq!(front.account, "remembered");
        assert!(super::super::Worker::finished(
            &heard.lock().unwrap().sessions[0].2
        ));
        assert_eq!(app.world().resource::<Messages<AppExit>>().len(), 0);
        // Idle, the next Escape quits, as Cancel does there (6.601).
        press(&mut app, KeyCode::Escape);
        assert_eq!(app.world().resource::<Messages<AppExit>>().len(), 1);
    }

    #[test]
    fn escape_on_the_idle_screen_closes_an_open_window_before_it_quits() {
        let (mut app, _) = app(vec![server("Example", "remembered")]);
        app.update();
        let options = app
            .world_mut()
            .spawn((
                crate::windows::WindowId::Options,
                Node::default(),
                crate::windows::Frame::default(),
            ))
            .id();
        press(&mut app, KeyCode::Escape);
        assert_eq!(
            *app.world().resource::<crate::escape::Escape>(),
            crate::escape::Escape::Close(crate::windows::WindowId::Options)
        );
        assert_eq!(app.world().resource::<Messages<AppExit>>().len(), 0);
        // Once it is closed, Escape quits.
        app.world_mut().get_mut::<Node>(options).unwrap().display = Display::None;
        press(&mut app, KeyCode::Escape);
        assert_eq!(app.world().resource::<Messages<AppExit>>().len(), 1);
    }

    #[test]
    fn escape_on_the_idle_screen_closes_the_corner_menu_before_it_quits() {
        let (mut app, _) = app(vec![server("Example", "remembered")]);
        app.update();
        app.world_mut()
            .resource_mut::<crate::windows::menu::Menu>()
            .open = true;
        press(&mut app, KeyCode::Escape);
        assert_eq!(
            *app.world().resource::<crate::escape::Escape>(),
            crate::escape::Escape::Close(crate::windows::WindowId::Selector)
        );
        assert_eq!(app.world().resource::<Messages<AppExit>>().len(), 0);
    }

    #[test]
    fn connect_logs_in_when_let_go_over_it_and_not_when_let_go_off_it() {
        use crate::clicks::testing::{click, press, release};
        let (mut app, heard) = app(vec![server("Example", "remembered")]);
        app.update();
        let connect = app
            .world_mut()
            .query::<(Entity, &Action)>()
            .iter(app.world())
            .find(|(_, action)| **action == Action::Connect)
            .map(|(connect, _)| connect)
            .unwrap();
        press(&mut app, Some(connect));
        assert!(!app.world().resource::<FrontEnd>().running());
        release(&mut app, None);
        assert!(!app.world().resource::<FrontEnd>().running());
        assert_eq!(heard.lock().unwrap().connects.len(), 0);
        click(&mut app, connect);
        assert!(app.world().resource::<FrontEnd>().running());
        assert_eq!(heard.lock().unwrap().connects.len(), 1);
    }

    #[test]
    fn the_navmesh_button_and_line_show_only_while_the_batch_is_offered() {
        let (mut app, _) = app(vec![server("Example", "remembered")]);
        app.update();
        let shown = |app: &mut App| {
            let buttons = app
                .world_mut()
                .query_filtered::<(), With<navmesh_prebuild::Toggle>>()
                .iter(app.world())
                .count();
            let line = app
                .world_mut()
                .query::<&Text>()
                .iter(app.world())
                .any(|text| text.0.starts_with("Navmeshes:"));
            (buttons, line)
        };
        assert_eq!(shown(&mut app), (0, false));
        let folder = std::env::temp_dir().join("eq-prebuild-form");
        app.insert_resource(navmesh_prebuild::NavmeshPrebuild::installed(
            folder.clone(),
            folder,
            eq_client_assets::ui::InstalledClient::Titanium,
        ));
        app.update();
        assert_eq!(shown(&mut app), (1, true));
    }

    #[test]
    fn a_login_that_ends_shows_the_login_screen_again_with_the_reason() {
        let (mut app, heard) = app(vec![server("Example", "remembered")]);
        app.world_mut().resource_mut::<FrontEnd>().account = "typed".into();
        app.world_mut().resource_mut::<FrontEnd>().request = Some(Request::Connect);
        app.update();
        let (updates, thread) = {
            let heard = heard.lock().unwrap();
            let (updates, _, thread) = &heard.sessions[0];
            (updates.clone(), thread.clone())
        };
        *thread.reason.lock().unwrap() = Some("Login account or password was rejected".into());
        updates
            .send(eq_client_core::WorldUpdate::Connection(
                eq_client_core::world::Link::Ended,
            ))
            .unwrap();
        // The news reaches the world as the session's receiver would hand it.
        let update = {
            let front = app.world().resource::<crate::online::Updates>();
            front
                .0
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .try_recv()
                .unwrap()
        };
        crate::online::testing::apply(&mut app.world_mut().resource_mut::<OnlineState>(), &update);
        app.update();
        let front = app.world().resource::<FrontEnd>();
        assert!(!front.running());
        assert_eq!(front.status, "Login account or password was rejected");
        // The account typed stays for another try.
        assert_eq!(front.account, "typed");
        assert!(super::super::Worker::finished(&thread));
        // The session's channels are let go.
        assert!(
            app.world()
                .resource::<crate::online::Updates>()
                .0
                .lock()
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn a_login_server_on_another_installation_reopens_and_one_unavailable_says_why() {
        let mut other = server("Elsewhere", "someone");
        other.availability = Availability::Reopens("C:/Elsewhere".into());
        let mut missing = server("Missing", "");
        missing.availability = Availability::Unavailable("No installation".into());
        let (mut app, _) = app(vec![other, missing]);
        app.world_mut().resource_mut::<FrontEnd>().request = Some(Request::Connect);
        app.update();
        assert_ne!(app.world().resource::<Messages<AppExit>>().len(), 0);
        // Choosing the unavailable one says why, and Connect does nothing.
        app.world_mut().resource_mut::<FrontEnd>().choose(1);
        app.world_mut().resource_mut::<FrontEnd>().account = "someone".into();
        app.world_mut().resource_mut::<FrontEnd>().request = Some(Request::Connect);
        app.update();
        let front = app.world().resource::<FrontEnd>();
        assert!(!front.running());
        assert_eq!(front.status, "No installation");
    }
}
