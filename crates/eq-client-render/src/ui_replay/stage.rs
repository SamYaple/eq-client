//! Runs a recording through the client's own systems, with no window, no
//! graphics device, no installed game and no server.
//!
//! Each recorded frame becomes one update of the app: its clock moves by the
//! recorded time, its input is written where winit writes it, and its news
//! goes in the channel the session writes to. A recording holds only what
//! kind of news came, so the test supplies the updates ([`News`]).
use super::{
    format::{Control, Frame, Input, Outcome, Setup, kind, read::Recording, variant},
    record::{Controls, Entry, listen},
};
use crate::windows::{Shown, WindowId};
use bevy::{
    ecs::{
        schedule::{Schedules, SingleThreadedExecutor},
        system::RunSystemOnce,
    },
    input::{
        ButtonState,
        keyboard::{KeyboardFocusLost, KeyboardInput},
        mouse::{MouseButtonInput, MouseMotion, MouseScrollUnit, MouseWheel},
        touch::TouchPhase,
    },
    prelude::*,
    render::{
        RenderPlugin,
        settings::{RenderCreation, WgpuSettings},
    },
    time::TimeUpdateStrategy,
    window::{
        CursorLeft, CursorMoved, PrimaryWindow, WindowEvent, WindowFocused, WindowResolution,
    },
};
use eq_client_core::{ClientCommand, WorldEvent, WorldUpdate, world::Link};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, SyncSender, sync_channel},
    time::{Duration, Instant},
};

mod questions;
mod rest;
mod still_pointer;

/// The recordings and the small skin, made for these tests, beside the
/// scenarios.
fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui_replay/stage")
}

/// Reads one of the recordings.
fn recording(name: &str) -> Recording {
    let path = folder().join(name).with_extension("jsonl");
    let lines = std::fs::read_to_string(&path).expect("the recording is there");
    Recording::parse(&lines).unwrap_or_else(|error| panic!("{name}: {error}"))
}

/// The admission the stage's character plays in.
pub(super) const SESSION: u64 = 1;

/// Frames the interface takes to be built and laid out before a replay.
const SETTLE: usize = 10;

/// Makes the next update of one kind, given the frame's time.
type Make = Box<dyn FnMut(Instant) -> WorldUpdate>;

/// Where a replay's news comes from: the updates themselves, by the kind the
/// recording names.
#[derive(Default)]
pub(super) struct News {
    makes: BTreeMap<String, Option<Make>>,
}

impl News {
    /// Makes this kind's updates, one each time the recording names it.
    pub(super) fn with(
        mut self,
        kind: &str,
        make: impl FnMut(Instant) -> WorldUpdate + 'static,
    ) -> Self {
        self.makes.insert(kind.into(), Some(Box::new(make)));
        self
    }

    /// Leaves this kind out: what is replayed does not depend on it.
    pub(super) fn without(mut self, kind: &str) -> Self {
        self.makes.insert(kind.into(), None);
        self
    }

    /// The kinds the recording names that nothing here speaks for.
    fn missing(&self, recording: &Recording) -> BTreeMap<String, usize> {
        let mut missing = BTreeMap::new();
        for named in recording.frames.iter().flat_map(|frame| &frame.news) {
            if !self.makes.contains_key(named) {
                *missing.entry(named.clone()).or_default() += 1;
            }
        }
        missing
    }

    fn next(&mut self, named: &str, now: Instant) -> Option<WorldUpdate> {
        let update = self.makes.get_mut(named)?.as_mut()?(now);
        assert_eq!(kind(&update), named, "the test made another kind of update");
        Some(update)
    }
}

/// What a replay did.
#[derive(Debug, Default)]
pub(super) struct Run {
    /// Each frame as the recorder saw it.
    pub(super) frames: Vec<Frame>,
    /// Each command the client asked its session to send, with its frame.
    pub(super) sent: Vec<(usize, ClientCommand)>,
    /// What did not begin as the recording's did: windows, by name, and
    /// parts of the setup.
    pub(super) unlike: Vec<String>,
    /// Each recorded control that was not on screen in its frame.
    pub(super) absent: Vec<(usize, Control)>,
}

impl Run {
    /// The first frame that did not do what the recording says, in words.
    pub(super) fn difference(&self, recording: &Recording) -> Option<String> {
        let absent = self.absent.first();
        let differs = recording
            .frames
            .iter()
            .zip(&self.frames)
            .position(|(recorded, played)| recorded.did != played.did);
        let at = [absent.map(|(at, _)| *at), differs]
            .into_iter()
            .flatten()
            .min()?;
        let mut words = format!("frame {at} is the first to differ:");
        if let Some((_, control)) = absent.filter(|(frame, _)| *frame == at) {
            let _ = write!(words, " {control:?} was not on screen;");
        }
        let _ = write!(
            words,
            " it did {:?}, and the recording did {:?}",
            self.frames[at].did, recording.frames[at].did
        );
        if !self.unlike.is_empty() {
            let _ = write!(words, "; these began otherwise: {:?}", self.unlike);
        }
        Some(words)
    }

    /// The frames without where the pointer was: windows are placed anew as
    /// their layout changes, and what a run does must not change with it.
    pub(super) fn anywhere(frames: &[Frame]) -> Vec<Frame> {
        let mut frames = frames.to_vec();
        for frame in &mut frames {
            frame.input.retain(|input| !matches!(input, Input::Move(_)));
            if let Some((_, at)) = &mut frame.on {
                *at = Vec2::ZERO;
            }
        }
        frames
    }

    /// The controls clicked, in order.
    pub(super) fn clicked(&self) -> Vec<&Control> {
        self.frames
            .iter()
            .flat_map(|frame| &frame.did)
            .filter_map(|did| match did {
                Outcome::Clicked(control) => Some(control),
                _ => None,
            })
            .collect()
    }
}

/// The client with a character in an empty zone.
pub(super) struct Stage {
    pub(super) app: App,
    window: Entity,
    now: Instant,
    updates: SyncSender<WorldUpdate>,
    commands: Receiver<ClientCommand>,
    entries: Receiver<Entry>,
    /// What this stage could not set up as the recording says.
    unlike: Vec<String>,
}

impl Stage {
    /// Sets the client up as the recording says it was.
    pub(super) fn new(recording: &Recording) -> Self {
        let mut stage = Self::before_play(&recording.setup);
        stage.enter();
        // Only now, so entering the zone looked for none of its files.
        stage
            .app
            .world_mut()
            .resource_mut::<crate::ViewerSettings>()
            .0
            .eq_directory = Some(folder().join("installed"));
        stage.dress(&recording.setup);
        while stage.commands.try_recv().is_ok() {}
        // The recorder starts here, as the recording did when a character
        // came to play.
        stage.record();
        stage
    }

    /// The client with no character in the world yet.
    pub(super) fn before_play(setup: &Setup) -> Self {
        let (updates, news) = sync_channel(4096);
        let (outbox, commands) = sync_channel(4096);
        let mut app = client(
            Window {
                resolution: WindowResolution::new(setup.size.x, setup.size.y)
                    .with_scale_factor_override(setup.scale),
                focused: true,
                ..default()
            },
            news,
            outbox,
        );
        for (_, schedule) in app.world_mut().resource_mut::<Schedules>().iter_mut() {
            // Systems with no order between them run in the same one each time.
            schedule.set_executor(SingleThreadedExecutor::new());
        }
        app.finish();
        app.cleanup();
        let window = app
            .world_mut()
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(app.world())
            .expect("the stage has one window");
        let mut stage = Self {
            app,
            window,
            now: Instant::now(),
            updates,
            commands,
            entries: std::sync::mpsc::channel().1,
            unlike: Vec::new(),
        };
        // As the window system says when the window opens.
        stage.input(Input::Focus(true), None);
        stage
    }

    /// Starts the recorder.
    pub(super) fn record(&mut self) {
        self.entries = listen(&mut self.app);
    }

    /// Brings the character into the world.
    pub(super) fn enter(&mut self) {
        for update in [
            WorldUpdate::Game(WorldEvent::Entered {
                capabilities: eq_client_core::Capability::ALL.to_vec(),
                choices: Vec::new(),
                session_id: SESSION,
                zone: "qeytoqrg".into(),
                player: Box::new(crate::online::testing::player(7)),
                far_clip: None,
                server: eq_client_core::stand_in_server(eq_client_core::GameDialect::default()),
                zone_id: 0,
            }),
            WorldUpdate::Connection(Link::Connected),
        ] {
            self.updates.send(update).expect("the window takes news");
        }
        for _ in 0..SETTLE {
            self.update(Duration::from_millis(16));
        }
    }

    /// Scales the interface and opens and closes windows as the recording
    /// began, and notes what came out otherwise.
    fn dress(&mut self, setup: &Setup) {
        let percent = format!("{:.0}", setup.ui_scale * 100.0)
            .parse()
            .expect("a scale is a whole number of percent");
        self.app
            .world_mut()
            .resource_mut::<crate::options::OptionsState>()
            .options
            .set_level(eq_client_core::options::Level::UiScale, percent);
        let mut shown = self.app.world_mut().resource_mut::<Shown>();
        for id in shown.ids().collect::<Vec<_>>() {
            shown.choose(id, false);
        }
        for id in setup
            .windows
            .iter()
            .filter_map(|name| WindowId::named(name))
        {
            shown.choose(id, true);
        }
        for _ in 0..SETTLE {
            self.update(Duration::from_millis(16));
        }
        let shown = self.app.world().resource::<Shown>();
        let here: BTreeSet<_> = shown
            .ids()
            .filter(|id| shown.displayed(*id))
            .map(|id| id.key().into_owned())
            .collect();
        let there: BTreeSet<_> = setup.windows.iter().cloned().collect();
        self.unlike = here.symmetric_difference(&there).cloned().collect();
        let scale = self.app.world().resource::<UiScale>().0;
        if (scale - setup.ui_scale).abs() > 0.005 {
            self.unlike.push(format!("interface scale {scale}"));
        }
        let settings = self.app.world().resource::<crate::ViewerSettings>();
        let client = variant(&settings.0.installed_client);
        if client != setup.client {
            self.unlike.push(format!("installed client {client}"));
        }
    }

    /// Runs one frame this long after the last.
    fn update(&mut self, after: Duration) {
        self.now += after;
        let world = self.app.world_mut();
        world.insert_resource(TimeUpdateStrategy::ManualInstant(self.now));
        world.insert_resource(crate::real_clock::TestNow(self.now));
        world
            .resource_mut::<crate::outbox::Outbox>()
            .set_test_time(self.now);
        self.app.update();
    }

    /// Runs one frame that reads this input, and gives what was recorded.
    pub(super) fn frame(&mut self, input: Input) -> Vec<Entry> {
        self.input(input, None);
        self.update(Duration::from_millis(16));
        self.entries.try_iter().collect()
    }

    /// The last frame recorded since this was asked before.
    fn taken(&mut self) -> Option<Frame> {
        self.entries
            .try_iter()
            .filter_map(|entry| match entry {
                Entry::Frame(frame) => Some(frame),
                Entry::Setup(_) => None,
            })
            .last()
    }

    /// Plays the recording, or says which news nobody supplies.
    pub(super) fn play(&mut self, recording: &Recording, news: News) -> Result<Run, String> {
        self.watch(recording, news, |_, _| ())
    }

    /// Plays the recording and shows the client as each frame leaves it.
    pub(super) fn watch(
        &mut self,
        recording: &Recording,
        mut news: News,
        mut look: impl FnMut(usize, &World),
    ) -> Result<Run, String> {
        let missing = news.missing(recording);
        if !missing.is_empty() {
            return Err(format!(
                "the replay is given no news of these kinds: {missing:?}"
            ));
        }
        let mut run = Run {
            unlike: self.unlike.clone(),
            ..default()
        };
        for (at, frame) in recording.frames.iter().enumerate() {
            let on = frame.on.as_ref().and_then(|(control, place)| {
                let found = self.place(control, *place);
                if found.is_none() {
                    run.absent.push((at, control.clone()));
                }
                found
            });
            for input in &frame.input {
                self.input(*input, on);
            }
            let after = Duration::from_micros(frame.us);
            for named in &frame.news {
                if let Some(update) = news.next(named, self.now + after) {
                    self.updates.send(update).expect("the window takes news");
                }
            }
            self.update(after);
            run.frames
                .push(self.taken().expect("a character plays in every frame"));
            look(at, self.app.world());
            run.sent
                .extend(self.commands.try_iter().map(|command| (at, command)));
        }
        Ok(run)
    }

    /// Where this part of the control is now, in physical pixels.
    fn place(&mut self, named: &Control, part: Vec2) -> Option<Vec2> {
        let world = self.app.world_mut();
        let control = world
            .run_system_once_with(
                |In(named): In<Control>, controls: Controls| controls.find(&named),
                named.clone(),
            )
            .expect("the controls can be read")?;
        let node = world.get::<ComputedNode>(control)?;
        let transform = world.get::<UiGlobalTransform>(control)?;
        Some(transform.transform_point2((part - 0.5) * node.size()))
    }

    /// Gives the window one input as winit does. A button goes down or up on
    /// the recorded part of its control, wherever the control is now.
    fn input(&mut self, input: Input, on: Option<Vec2>) {
        let window = self.window;
        match input {
            Input::Move(at) => self.point(at),
            Input::Leave => {
                self.window().set_physical_cursor_position(None);
                self.write(CursorLeft { window });
            }
            Input::Motion(delta) => self.write(MouseMotion { delta }),
            Input::Button(button, down) => {
                // The pointer is moved only if the control is elsewhere now.
                if let Some(at) = on
                    && self
                        .window()
                        .physical_cursor_position()
                        .is_none_or(|now| now.distance(at) > 1.0)
                {
                    self.point(at);
                }
                self.write(MouseButtonInput {
                    button,
                    state: state(down),
                    window,
                });
            }
            Input::Wheel { lines, by } => self.write(MouseWheel {
                unit: if lines {
                    MouseScrollUnit::Line
                } else {
                    MouseScrollUnit::Pixel
                },
                x: by.x,
                y: by.y,
                window,
                phase: TouchPhase::Moved,
            }),
            Input::Key { key, down, repeat } => {
                let held = self.app.world().resource::<ButtonInput<KeyCode>>();
                let shift = held.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
                let chorded = held.any_pressed([
                    KeyCode::ControlLeft,
                    KeyCode::ControlRight,
                    KeyCode::AltLeft,
                    KeyCode::AltRight,
                ]);
                let (logical_key, text) = eq_client_script::parse::typed(key, shift, chorded);
                self.write(KeyboardInput {
                    key_code: key,
                    logical_key,
                    state: state(down),
                    text: text.filter(|_| down).map(Into::into),
                    repeat,
                    window,
                });
            }
            Input::Focus(focused) => {
                self.window().focused = focused;
                self.write(WindowFocused { window, focused });
            }
            Input::KeyboardLost => self.write(KeyboardFocusLost),
        }
    }

    fn point(&mut self, at: Vec2) {
        let window = self.window;
        let mut shown = self.window();
        shown.set_physical_cursor_position(Some(at.as_dvec2()));
        let position = at / shown.scale_factor();
        self.write(CursorMoved {
            window,
            position,
            delta: None,
        });
    }

    fn window(&mut self) -> Mut<'_, Window> {
        self.app
            .world_mut()
            .get_mut::<Window>(self.window)
            .expect("the window stays open")
    }

    /// Writes an event to its own readers and to those of every event.
    fn write<M: Message + Clone + Into<WindowEvent>>(&mut self, event: M) {
        let world = self.app.world_mut();
        world.write_message(event.clone());
        world.write_message::<WindowEvent>(event.into());
    }
}

const fn state(down: bool) -> ButtonState {
    if down {
        ButtonState::Pressed
    } else {
        ButtonState::Released
    }
}

/// The client as `run` builds it, without what reaches outside the process:
/// no graphics device, sound, log files, installed game or settings folder.
fn client(window: Window, news: Receiver<WorldUpdate>, outbox: SyncSender<ClientCommand>) -> App {
    let mut app = App::new();
    app.init_resource::<crate::ViewerSettings>()
        .init_resource::<crate::spellbook::SpellNames>()
        .init_resource::<crate::hud::messages::Messages>()
        .init_resource::<crate::login::LoginStrings>()
        .insert_resource(crate::purchases::Titles::load(None, default()))
        .insert_resource(crate::start_scene::PendingZone {
            zone: Some(empty_zone()),
            character: None,
        })
        .insert_resource(crate::online::OnlineState::new(true))
        .insert_resource(crate::online::Updates(std::sync::Mutex::new(Some(news))))
        .insert_resource(crate::outbox::Outbox::new(Some(outbox)));
    crate::init_presentation(&mut app);
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(window),
                ..default()
            })
            .set(RenderPlugin {
                render_creation: RenderCreation::Automatic(Box::new(WgpuSettings {
                    backends: None,
                    ..default()
                })),
                ..default()
            })
            .disable::<bevy::winit::WinitPlugin>()
            .disable::<bevy::log::LogPlugin>()
            .disable::<bevy::audio::AudioPlugin>(),
    )
    .init_asset::<bevy::audio::AudioSource>()
    .init_asset::<crate::zone_audio::MidiMusic>()
    .init_asset::<crate::sounds::realism::SpatialSound>();
    app.add_systems(Startup, crate::start_scene::setup_scene);
    crate::schedule(&mut app);
    crate::features(&mut app);
    crate::scene(&mut app);
    crate::navigation::install(&mut app);
    crate::loading::install(&mut app);
    crate::device_pixels::install(&mut app);
    crate::install_overlays(&mut app);
    crate::install_script(&mut app, (None, None), true);
    app
}

pub(crate) fn empty_zone() -> eq_client_assets::ZoneAsset {
    eq_client_assets::ZoneAsset {
        layout: eq_client_assets::ZoneLayout::default(),
        surface_light: eq_client_assets::SurfaceLight::default(),
        pictureless: Vec::new(),
        regions: default(),
        short_name: "qeytoqrg".into(),
        primitives: Vec::new(),
        terrain_materials: Vec::new(),
        point_lights: Vec::new(),
        day_light: None,
        sky_light: None,
        own_ambient: [0.0; 3],
        textures: Vec::new(),
        models: Vec::new(),
        objects: Vec::new(),
        objects_unplaced: 0,
        object_skins_skipped: 0,
        object_lights_skipped: 0,
        collision: Vec::new(),
    }
}
