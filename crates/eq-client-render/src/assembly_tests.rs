//! Builds the viewer the way [`run`](super::run) does, without a screen or
//! a graphics card, for each kind of launch a player makes.
use super::*;
use crate::login::testing as login_testing;
use bevy::ecs::schedule::{InternedScheduleLabel, ScheduleLabel, Schedules};
use bevy::render::{RenderPlugin, settings::WgpuSettings};

/// The far ends of a session's channels and its thread. The session has ended
/// once these are gone.
pub(crate) type Far = (
    std::sync::mpsc::SyncSender<eq_client_core::WorldUpdate>,
    std::sync::mpsc::Receiver<eq_client_core::ClientCommand>,
    login_testing::Thread,
);

/// The launches a player can make.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Launch {
    /// The offline viewer.
    Offline,
    /// The login screen, with no session yet.
    Login,
    /// A session the launch began, driven by a script.
    Scripted,
}

fn logins() -> Box<dyn Logins> {
    Box::new(login_testing::Fake {
        servers: vec![login_testing::server("Example", "remembered")],
        heard: std::sync::Arc::default(),
    })
}

fn session() -> (Session, Far) {
    let (news, updates) = std::sync::mpsc::sync_channel(4);
    let (commands, queue) = std::sync::mpsc::sync_channel(4);
    let thread = login_testing::Thread::default();
    let session = Session {
        location_scope: None,
        spell_provider: eq_client_core::spell_tables::Binding::new(
            eq_client_core::spell_tables::Policy::Installed,
        ),
        updates,
        commands,
        worker: Box::new(thread.clone()),
    };
    (session, (news, queue, thread))
}

pub(crate) fn assembled(launch: Launch) -> (App, Option<Far>) {
    assembled_with(launch, ViewerConfig::default())
}

fn assembled_with(launch: Launch, mut config: ViewerConfig) -> (App, Option<Far>) {
    let (source, far) = match launch {
        Launch::Offline => (Source::Offline(Preview::default()), None),
        Launch::Login => (
            Source::Online {
                logins: logins(),
                session: None,
            },
            None,
        ),
        Launch::Scripted => {
            config.script = Some(
                script::Program::parse("wait(60000)\n", Path::new(".")).expect("a valid script"),
            );
            let (session, far) = session();
            (
                Source::Online {
                    logins: logins(),
                    session: Some(session),
                },
                Some(far),
            )
        }
    };
    let (mut app, final_status) = assemble(
        ui_replay::empty_zone(),
        None,
        config,
        source,
        without_a_screen,
    )
    .expect("no script control directory was asked for");
    assert!(final_status.is_none());
    app.finish();
    app.cleanup();
    (app, far)
}

/// The platform with no log, window or graphics card.
fn without_a_screen(platform: PluginGroupBuilder) -> PluginGroupBuilder {
    platform
        .set(RenderPlugin {
            render_creation: WgpuSettings {
                backends: None,
                ..default()
            }
            .into(),
            ..default()
        })
        .disable::<bevy::log::LogPlugin>()
        .disable::<bevy::winit::WinitPlugin>()
}

/// Why any of the app's schedules cannot be ordered. As a run does, this
/// takes each schedule out of the world while it builds.
fn refusals(app: &mut App) -> Vec<String> {
    let labels: Vec<InternedScheduleLabel> = app
        .world()
        .resource::<Schedules>()
        .iter()
        .map(|(_, schedule)| schedule.label())
        .collect();
    assert!(labels.contains(&Update.intern()));
    let mut refusals = Vec::new();
    for label in labels {
        let mut schedule = app
            .world_mut()
            .resource_mut::<Schedules>()
            .remove(label)
            .expect("the schedule was just listed");
        if let Err(error) = schedule.initialize(app.world_mut()) {
            refusals.push(format!("{label:?}: {error}"));
        }
        app.world_mut().resource_mut::<Schedules>().insert(schedule);
    }
    refusals
}

/// Every schedule has an order, and the first frames find every resource
/// their systems ask for.
fn builds_and_runs(launch: Launch) {
    let (mut app, _far) = assembled(launch);
    assert_eq!(refusals(&mut app), Vec::<String>::new());
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(app.should_exit(), None);
    let world = app.world();
    assert_eq!(
        world.resource::<online::OnlineState>().enabled,
        launch != Launch::Offline
    );
    assert_eq!(
        world.contains_resource::<script::Script>(),
        launch == Launch::Scripted,
        "{:?}",
        world.resource::<script::RunStatus>()
    );
}

#[test]
fn an_offline_launch_builds_and_runs() {
    builds_and_runs(Launch::Offline);
}

#[test]
fn a_login_launch_builds_and_runs() {
    builds_and_runs(Launch::Login);
}

#[test]
fn a_scripted_session_launch_builds_and_runs() {
    builds_and_runs(Launch::Scripted);
}

/// A session the launch began can admit the character before the first
/// frame, so the options know where their files are from the start.
#[test]
fn a_characters_own_options_are_read_before_the_first_frame() {
    let directory =
        std::env::temp_dir().join(format!("eq-client-assembled-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let mut saved = eq_client_core::options::Options::default();
    saved.wheel_zoom = !saved.wheel_zoom;
    std::fs::write(
        directory.join("options-ExampleWorld-Example.txt"),
        saved.text(),
    )
    .unwrap();
    let config = ViewerConfig {
        settings_directory: Some(directory.clone()),
        ..ViewerConfig::default()
    };
    let (app, _far) = assembled_with(Launch::Scripted, config);
    let example = profile_files::CharacterProfile {
        world: "ExampleWorld".into(),
        character: "Example".into(),
    };
    let own = app
        .world()
        .resource::<options::OptionsState>()
        .of(Some(&example));
    assert_eq!(own.wheel_zoom, saved.wheel_zoom);
    let _ = std::fs::remove_dir_all(&directory);
}

/// The log starts with the app's plugins, so what the launch met before that
/// has to wait for it.
#[test]
fn what_went_wrong_before_the_log_ran_reaches_it() {
    use bevy::log::{tracing, tracing_subscriber};
    let path = std::env::temp_dir().join(format!("eq-client-early-{}.log", std::process::id()));
    let config = ViewerConfig {
        early_warnings: vec!["Cannot read an example".into()],
        ..ViewerConfig::default()
    };
    let mut log = None;
    let _app = assemble(
        ui_replay::empty_zone(),
        None,
        config,
        Source::Offline(Preview::default()),
        |platform| {
            let started = tracing_subscriber::fmt()
                .with_ansi(false)
                .with_writer(std::fs::File::create(&path).unwrap())
                .finish();
            log = Some(tracing::subscriber::set_default(started));
            without_a_screen(platform)
        },
    )
    .expect("no script control directory was asked for");
    drop(log);
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(text.contains("Cannot read an example"), "{text}");
}
