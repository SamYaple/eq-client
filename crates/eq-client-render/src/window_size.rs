//! The desktop window placement and `--window-size` override, in physical
//! pixels, as a recording or screenshot of the window is measured. Bevy opens
//! a window at its size in the desktop's scaled pixels, so on a scaled
//! desktop (125%, 150%) the window is set to the asked size again once it
//! exists and knows its scale. The player may resize it after that.
use bevy::{
    ecs::system::NonSendMarker,
    prelude::*,
    window::{Monitor, PrimaryWindow, WindowCreated, WindowMode, WindowPosition, WindowResolution},
};

mod guard;
pub(crate) use guard::Bounds;

/// Windows surface admission also covers launches without an asked size.
pub(crate) fn protect(app: &mut App) {
    guard::install(app);
}

#[derive(Resource)]
enum Asked {
    Command(UVec2),
    Saved(Saved),
}

/// What the window opens at for an asked size.
pub(crate) fn resolution((width, height): (u32, u32)) -> WindowResolution {
    WindowResolution::new(width, height)
}

/// The inherited window placement is independent of the character. Explicit
/// geometry and capture/automation runs neither use nor change the preference.
pub(crate) fn launch(app: &mut App) {
    let config = &app.world().resource::<crate::ViewerSettings>().0;
    if let Some(size) = config.window_size {
        install(app, size);
        return;
    }
    let Some(directory) = config.settings_directory.as_ref() else {
        return;
    };
    if config.window_position.is_some()
        || config.screenshot.is_some()
        || config.bench.is_some()
        || config.script.is_some()
        || config.script_follow.is_some()
        || config.script_control.is_some()
    {
        return;
    }

    let mut geometry = Geometry::default();
    geometry.store.open(Some(directory));
    geometry.store.protect_existing_size(MAX_BYTES);
    if let Ok(Some(text)) = geometry.store.load_bounded(FILE, MAX_BYTES) {
        if let Some(saved) = Saved::parse(&text) {
            geometry.store.loaded_text(saved.text());
            request(app, Asked::Saved(saved));
        } else {
            geometry.store.protect(FILE, "invalid window placement");
        }
    }
    app.insert_resource(geometry)
        .add_systems(PostUpdate, remember);
}

const FILE: &str = "game-window.txt";
const MAX_BYTES: usize = 256;
/// How far a window's corner may lie outside its monitor. Windows counts an
/// invisible border into it, 8 pixels on an unscaled desktop, so one snapped to
/// an edge or maximized starts outside.
const BORDER: i32 = 16;

#[derive(Default, Resource)]
pub(crate) struct Geometry {
    store: crate::profile_files::Store,
    last: Option<Saved>,
}

impl AsMut<crate::profile_files::Store> for Geometry {
    fn as_mut(&mut self) -> &mut crate::profile_files::Store {
        &mut self.store
    }
}

/// Physical drawing-area size and, where the desktop reports one, the
/// window's outer corner. Desktop coordinates can be negative.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Saved {
    size: UVec2,
    corner: Option<IVec2>,
    maximized: bool,
}

impl Saved {
    fn normal(window: &Window) -> Self {
        Self {
            size: window.resolution.physical_size(),
            corner: match window.position {
                WindowPosition::At(position) => Some(position),
                _ => None,
            },
            maximized: false,
        }
    }

    fn parse(text: &str) -> Option<Self> {
        let text = text.trim_end();
        let normal = text.strip_suffix(" maximized");
        let mut fields = normal.unwrap_or(text).split_ascii_whitespace();
        let size = UVec2::new(fields.next()?.parse().ok()?, fields.next()?.parse().ok()?);
        let corner = match fields.next() {
            Some(x) => Some(IVec2::new(x.parse().ok()?, fields.next()?.parse().ok()?)),
            None => None,
        };
        (fields.next().is_none() && size.min_element() > 0).then_some(Self {
            size,
            corner,
            maximized: normal.is_some(),
        })
    }

    fn text(self) -> String {
        let UVec2 { x: w, y: h } = self.size;
        let state = if self.maximized { " maximized" } else { "" };
        match self.corner {
            Some(IVec2 { x, y }) => format!("{w} {h} {x} {y}{state}\n"),
            None => format!("{w} {h}{state}\n"),
        }
    }

    /// Keep the desktop's initial placement if the old monitor is gone.
    /// Only restore a corner if the whole drawing area still fits there.
    fn restore(self, window: &mut Window, monitors: &Query<&Monitor>) -> Option<UVec2> {
        let mut size = None;
        for monitor in monitors {
            if !self.size.cmple(monitor.physical_size()).all() {
                continue;
            }
            size = Some(self.size);
            if let Some(corner) = self.corner {
                let offset = corner.as_i64vec2() - monitor.physical_position.as_i64vec2();
                let room = (monitor.physical_size() - self.size).as_i64vec2();
                let border = IVec2::splat(BORDER).as_i64vec2();
                if offset.cmpge(-border).all() && offset.cmple(room + border).all() {
                    window.position = WindowPosition::At(corner);
                    break;
                }
            }
        }
        size
    }
}

#[derive(Clone, Copy)]
enum Desktop {
    Normal,
    Maximized,
    Suspended,
}

// Bevy exposes a maximize request, but only the window manager can say
// whether it happened. A snapped window can be just as large.
fn desktop(entity: Entity) -> Desktop {
    bevy::winit::WINIT_WINDOWS.with_borrow(|windows| {
        let Some(window) = windows.get_window(entity) else {
            return Desktop::Normal;
        };
        if window.is_minimized() == Some(true) || window.fullscreen().is_some() {
            Desktop::Suspended
        } else if window.is_maximized() {
            Desktop::Maximized
        } else {
            Desktop::Normal
        }
    })
}

fn remember(
    _main_thread: NonSendMarker,
    windows: Query<(Entity, Ref<Window>), With<PrimaryWindow>>,
    monitors: Query<&Monitor>,
    mut geometry: ResMut<Geometry>,
    clock: crate::real_clock::RealClock,
) {
    let now = clock.now();
    geometry.store.retry(now);
    let Ok((entity, window)) = windows.single() else {
        return;
    };
    // Some window managers require round trips for these flags. Do not
    // ask each frame while the window is unchanged.
    if window.is_changed() {
        geometry.observe(&window, desktop(entity), &monitors, now);
    }
}

impl Geometry {
    /// Fullscreen must also return to a maximized window with its original
    /// restore bounds. Keep those bounds through the mode change.
    pub(super) fn maximized_bounds(&self) -> Option<(WindowPosition, UVec2)> {
        let normal = self.last.filter(|s| s.maximized)?;
        Some((
            normal
                .corner
                .map_or(WindowPosition::Automatic, WindowPosition::At),
            normal.size,
        ))
    }

    fn observe(
        &mut self,
        window: &Window,
        desktop: Desktop,
        monitors: &Query<&Monitor>,
        now: std::time::Instant,
    ) {
        if window.mode != WindowMode::Windowed
            || window.resolution.physical_size().min_element() == 0
        {
            return;
        }
        let current = match desktop {
            Desktop::Suspended => return,
            Desktop::Normal => Saved::normal(window),
            Desktop::Maximized => {
                let Some(normal) = self.last else { return };
                Saved {
                    maximized: true,
                    ..normal
                }
            }
        };
        if self.last == Some(current) {
            return;
        }
        // A minimized window can move completely off the desktop before its
        // zero-size notification arrives. Do not replace the last usable pair.
        if let Some(origin) = current.corner
            && !current.maximized
            && !monitors.is_empty()
            && !monitors.iter().any(|monitor| {
                let offset = origin.as_i64vec2() - monitor.physical_position.as_i64vec2();
                offset.cmplt(monitor.physical_size().as_i64vec2()).all()
                    && offset.cmpgt(-current.size.as_i64vec2()).all()
            })
        {
            return;
        }
        // The desktop chose the first placement. Save only subsequent changes.
        if self.last.replace(current).is_some() {
            self.store.save(FILE.into(), current.text(), now);
        }
    }
}

/// Keeps the asked size once the window knows the desktop's scale.
fn install(app: &mut App, (width, height): (u32, u32)) {
    request(app, Asked::Command(UVec2::new(width, height)));
}

fn request(app: &mut App, asked: Asked) {
    protect(app);
    app.insert_resource(asked)
        .add_systems(Update, settle.before(crate::Stage::Settings));
}

/// Set position and size together after the desktop has reported its
/// monitors and scale. A later user resize remains in effect.
fn settle(
    mut created: MessageReader<WindowCreated>,
    asked: Res<Asked>,
    monitors: Query<&Monitor>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    mut bounds: Bounds,
    mut geometry: Option<ResMut<Geometry>>,
) {
    for created in created.read() {
        if let Ok(mut window) = windows.get_mut(created.window) {
            let size = match *asked {
                Asked::Command(size) => Some(size),
                Asked::Saved(saved) => saved.restore(&mut window, &monitors),
            };
            if let Some(size) = size {
                bounds.set(created.window, &mut window, size);
            }
            // Bevy applies position and physical size first, then maximizes.
            if let Asked::Saved(saved) = *asked
                && saved.maximized
            {
                // The first desktop report can already be maximized. Retain
                // the normal placement admitted above, even in that case.
                if let Some(geometry) = geometry.as_deref_mut() {
                    geometry.last = Some(Saved::normal(&window));
                }
                window.set_maximized(true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) mod guard;

    /// A window as Bevy creates it on a desktop at `scale`: the asked size
    /// taken as scaled pixels.
    fn created(app: &mut App, scale: f32) -> Entity {
        let mut resolution = resolution((1920, 1080));
        resolution.set_scale_factor_and_apply_to_physical_size(scale);
        let window = app
            .world_mut()
            .spawn((
                Window {
                    resolution,
                    ..default()
                },
                PrimaryWindow,
            ))
            .id();
        app.world_mut().write_message(WindowCreated { window });
        app.update();
        window
    }

    fn physical(app: &App, window: Entity) -> UVec2 {
        app.world()
            .get::<Window>(window)
            .unwrap()
            .resolution
            .physical_size()
    }

    #[test]
    fn the_window_draws_the_asked_pixels_on_a_scaled_desktop_too() {
        let mut app = App::new();
        app.add_message::<WindowCreated>();
        install(&mut app, (1920, 1080));
        let unscaled = created(&mut app, 1.0);
        assert_eq!(physical(&app, unscaled), UVec2::new(1920, 1080));
        // At 150%, Bevy made it 2880x1620, so it's set back to the asked size.
        let scaled = created(&mut app, 1.5);
        assert_eq!(physical(&app, scaled), UVec2::new(1920, 1080));
        // Once created, the player's own size stays.
        app.world_mut()
            .get_mut::<Window>(scaled)
            .unwrap()
            .resolution
            .set_physical_resolution(1280, 720);
        app.update();
        assert_eq!(physical(&app, scaled), UVec2::new(1280, 720));
    }

    struct Folder(crate::profile_files::Scratch);
    impl Folder {
        fn start(&self, scale: f32, second: bool, cli: Option<(u32, u32)>) -> (App, Entity) {
            let (mut app, entity) = self.opening(scale, second, cli);
            app.update();
            (app, entity)
        }

        fn opening(&self, scale: f32, second: bool, cli: Option<(u32, u32)>) -> (App, Entity) {
            let mut app = App::new();
            app.add_message::<WindowCreated>();
            app.insert_resource(crate::ViewerSettings(crate::ViewerConfig {
                settings_directory: Some(self.0.0.clone()),
                window_size: cli,
                ..default()
            }));
            for x in [0, -1920].into_iter().take(if second { 2 } else { 1 }) {
                app.world_mut().spawn(bevy::window::Monitor {
                    physical_position: IVec2::new(x, 0),
                    physical_width: 1920,
                    physical_height: 1080,
                    scale_factor: f64::from(scale),
                    name: None,
                    refresh_rate_millihertz: None,
                    video_modes: Vec::new(),
                });
            }
            launch(&mut app);
            let mut window = crate::primary_window(true, true, None, cli, true);
            window
                .resolution
                .set_scale_factor_and_apply_to_physical_size(scale);
            let entity = app.world_mut().spawn((window, PrimaryWindow)).id();
            app.world_mut()
                .write_message(WindowCreated { window: entity });
            (app, entity)
        }

        fn save(&self) {
            let (mut app, entity) = self.start(1.0, true, None);
            let mut window = app.world_mut().get_mut::<Window>(entity).unwrap();
            window.resolution.set_physical_resolution(1111, 777);
            window.position = bevy::window::WindowPosition::At(IVec2::new(-1720, 42));
            app.update();

            // Neither a minimized window nor the following fullscreen size
            // belongs in the windowed placement.
            let mut window = app.world_mut().get_mut::<Window>(entity).unwrap();
            window.position = bevy::window::WindowPosition::At(IVec2::splat(-32000));
            app.update();
            let mut window = app.world_mut().get_mut::<Window>(entity).unwrap();
            window.resolution.set_physical_resolution(0, 0);
            app.update();
            let mut window = app.world_mut().get_mut::<Window>(entity).unwrap();
            window.mode = bevy::window::WindowMode::BorderlessFullscreen(
                bevy::window::MonitorSelection::Current,
            );
            window.resolution.set_physical_resolution(1920, 1080);
            app.update();
        }
    }

    #[test]
    fn a_restart_restores_windowed_pixels_and_position_after_fullscreen_and_a_cli_run() {
        let folder = Folder(crate::profile_files::Scratch::new());
        folder.save();
        let (app, id) = folder.start(1.5, true, Some((1280, 720)));
        assert_eq!(physical(&app, id), UVec2::new(1280, 720));
        drop(app);
        let (app, id) = folder.start(1.5, true, None);
        assert_eq!(physical(&app, id), UVec2::new(1111, 777));
        assert_eq!(
            app.world().get::<Window>(id).unwrap().position,
            bevy::window::WindowPosition::At(IVec2::new(-1720, 42))
        );
    }

    #[test]
    fn removing_a_monitor_leaves_the_window_reachable_at_its_remembered_size() {
        let folder = Folder(crate::profile_files::Scratch::new());
        folder.save();
        let (app, id) = folder.start(1.0, false, None);
        assert_eq!(
            app.world().get::<Window>(id).unwrap().position,
            bevy::window::WindowPosition::Automatic
        );
        assert_eq!(physical(&app, id), UVec2::new(1111, 777));
    }
    #[test]
    fn a_bad_placement_file_is_left_alone() {
        for text in ["invalid", "123 0", "1200 700 15", "500 400 10 10 99"] {
            let folder = Folder(crate::profile_files::Scratch::new());
            let path = folder.0.0.join(FILE);
            std::fs::write(&path, text).unwrap();
            folder.save();
            assert_eq!(std::fs::read_to_string(path).unwrap(), text);
        }
    }

    #[test]
    fn saved_placement_stays_within_current_monitors() {
        let folder = Folder(crate::profile_files::Scratch::new());
        let path = folder.0.0.join(FILE);
        std::fs::write(&path, "4294967295 400 15 5").unwrap();
        let (app, id) = folder.start(1.0, true, None);
        assert_eq!(
            physical(&app, id),
            WindowResolution::default().physical_size()
        );
        drop(app);
        std::fs::write(&path, "1100 700 2147483647 -2147483648").unwrap();
        let (app, id) = folder.start(1.0, true, None);
        assert_eq!(physical(&app, id), UVec2::new(1100, 700));
        assert_eq!(
            app.world().get::<Window>(id).unwrap().position,
            WindowPosition::Automatic
        );
    }

    #[test]
    fn a_window_snapped_to_an_edge_or_maximized_opens_there_again() {
        for (size, corner) in [
            (UVec2::new(946, 1033), IVec2::new(-7, 0)),
            (UVec2::new(946, 1033), IVec2::new(953, 0)),
            (UVec2::new(1920, 1017), IVec2::splat(-8)),
        ] {
            let folder = Folder(crate::profile_files::Scratch::new());
            let saved = Saved {
                size,
                corner: Some(corner),
                maximized: false,
            };
            std::fs::write(folder.0.0.join(FILE), saved.text()).unwrap();
            let (app, id) = folder.start(1.0, true, None);
            assert_eq!(physical(&app, id), size);
            let window = app.world().get::<Window>(id).unwrap();
            assert_eq!(window.position, WindowPosition::At(corner));
        }
    }

    #[test]
    fn explicit_placement_and_automated_runs_keep_their_own_window() {
        let folder = Folder(crate::profile_files::Scratch::new());
        folder.save();
        for config in [
            crate::ViewerConfig {
                window_position: Some((50, 30)),
                ..default()
            },
            crate::ViewerConfig {
                script_control: Some("runner".into()),
                ..default()
            },
            crate::ViewerConfig {
                screenshot: Some("photo.png".into()),
                ..default()
            },
        ] {
            let mut app = App::new();
            app.insert_resource(crate::ViewerSettings(crate::ViewerConfig {
                settings_directory: Some(folder.0.0.clone()),
                ..config
            }));
            launch(&mut app);
            assert!(!app.world().contains_resource::<Asked>());
            assert!(!app.world().contains_resource::<Geometry>());
        }
    }

    #[test]
    fn only_the_frame_margin_may_extend_past_a_monitor_edge() {
        for (corner, fits) in [
            (IVec2::new(-16, 0), true),
            (IVec2::new(0, -16), true),
            (IVec2::new(836, 0), true),
            (IVec2::new(0, 396), true),
            (IVec2::new(-17, 0), false),
            (IVec2::new(0, -17), false),
            (IVec2::new(837, 0), false),
            (IVec2::new(0, 397), false),
        ] {
            let folder = Folder(crate::profile_files::Scratch::new());
            let saved = Saved {
                size: UVec2::new(1100, 700),
                corner: Some(corner),
                maximized: false,
            };
            std::fs::write(folder.0.0.join(FILE), saved.text()).unwrap();
            let (app, id) = folder.start(1.5, false, None);
            assert_eq!(physical(&app, id), saved.size);
            let expected = if fits {
                WindowPosition::At(corner)
            } else {
                WindowPosition::Automatic
            };
            assert_eq!(app.world().get::<Window>(id).unwrap().position, expected);
        }
    }

    #[test]
    fn the_frame_margin_does_not_wrap_on_a_wide_virtual_display() {
        let folder = Folder(crate::profile_files::Scratch::new());
        let saved = Saved {
            size: UVec2::new(1100, 700),
            corner: Some(IVec2::new(0, 5)),
            maximized: false,
        };
        std::fs::write(folder.0.0.join(FILE), saved.text()).unwrap();
        let (mut app, id) = folder.start(1.5, false, None);
        let world = app.world_mut();
        world
            .query::<&mut Monitor>()
            .single_mut(world)
            .unwrap()
            .physical_width = u32::MAX;
        world.get_mut::<Window>(id).unwrap().position = WindowPosition::Automatic;
        world.write_message(WindowCreated { window: id });
        app.update();
        assert_eq!(
            app.world().get::<Window>(id).unwrap().position,
            WindowPosition::At(IVec2::new(0, 5))
        );
    }

    #[test]
    fn a_maximized_restart_sets_the_normal_bounds_then_requests_maximize_once() {
        let folder = Folder(crate::profile_files::Scratch::new());
        std::fs::write(folder.0.0.join(FILE), "1111 777 -1720 42 maximized\n").unwrap();
        let (mut app, id) = folder.start(1.5, true, None);
        let mut window = app.world_mut().get_mut::<Window>(id).unwrap();
        assert_eq!(window.internal.take_maximize_request(), Some(true));
        assert_eq!(window.position, WindowPosition::At(IVec2::new(-1720, 42)));
        assert_eq!(physical(&app, id), UVec2::new(1111, 777));
        app.update();
        let mut window = app.world_mut().get_mut::<Window>(id).unwrap();
        assert_eq!(window.internal.take_maximize_request(), None);
    }

    /// Supply just the desktop state that the headless host cannot report.
    fn report(app: &mut App, state: Desktop) {
        use bevy::ecs::system::RunSystemOnce;
        app.world_mut()
            .run_system_once(
                move |windows: Query<&Window, With<PrimaryWindow>>,
                      monitors: Query<&Monitor>,
                      mut geometry: ResMut<Geometry>,
                      clock: crate::real_clock::RealClock| {
                    geometry.observe(windows.single().unwrap(), state, &monitors, clock.now());
                },
            )
            .unwrap();
    }

    #[test]
    fn only_a_real_maximize_keeps_the_preceding_normal_bounds_until_restore() {
        let folder = Folder(crate::profile_files::Scratch::new());
        let path = folder.0.0.join(FILE);
        folder.save();
        let (mut app, id) = folder.start(1.5, true, None);
        let mut window = app.world_mut().get_mut::<Window>(id).unwrap();
        window.position = WindowPosition::At(IVec2::new(-1932, -12));
        window.resolution.set_physical_resolution(1920, 1017);
        report(&mut app, Desktop::Maximized);
        let maximized = "1111 777 -1720 42 maximized\n";
        assert_eq!(std::fs::read_to_string(&path).unwrap(), maximized);
        report(&mut app, Desktop::Suspended);
        let mut window = app.world_mut().get_mut::<Window>(id).unwrap();
        window.mode = WindowMode::BorderlessFullscreen(bevy::window::MonitorSelection::Current);
        window.resolution.set_physical_resolution(1920, 1080);
        app.update();
        drop(app);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), maximized);

        let (mut app, id) = folder.start(1.5, true, Some((900, 600)));
        let mut window = app.world_mut().get_mut::<Window>(id).unwrap();
        assert_eq!(window.internal.take_maximize_request(), None);
        assert_eq!(window.resolution.physical_size(), UVec2::new(900, 600));
        drop(app);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), maximized);

        let (mut app, id) = folder.start(1.5, true, None);
        let mut window = app.world_mut().get_mut::<Window>(id).unwrap();
        assert_eq!(window.internal.take_maximize_request(), Some(true));
        assert_eq!(window.position, WindowPosition::At(IVec2::new(-1720, 42)));
        assert_eq!(window.resolution.physical_size(), UVec2::new(1111, 777));
        report(&mut app, Desktop::Maximized);
        report(&mut app, Desktop::Normal);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "1111 777 -1720 42\n"
        );
        // Even this same large rectangle can be a normal snapped window.
        let mut window = app.world_mut().get_mut::<Window>(id).unwrap();
        window.position = WindowPosition::At(IVec2::new(-1932, -12));
        window.resolution.set_physical_resolution(1920, 1017);
        app.update();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "1920 1017 -1932 -12\n"
        );
        let (mut app, id) = folder.start(1.5, true, None);
        let mut window = app.world_mut().get_mut::<Window>(id).unwrap();
        assert_eq!(window.internal.take_maximize_request(), None);
        assert_eq!(window.position, WindowPosition::At(IVec2::new(-1932, -12)));
        assert_eq!(window.resolution.physical_size(), UVec2::new(1920, 1017));
    }

    #[test]
    fn leaving_fullscreen_maximizes_again_over_the_original_normal_bounds() {
        let folder = Folder(crate::profile_files::Scratch::new());
        folder.save();
        let (app, id) = folder.start(1.5, true, None);
        fullscreen_round_trip(&folder, app, id);
    }

    #[test]
    fn an_already_maximized_first_desktop_report_preserves_the_restore_bounds() {
        let folder = Folder(crate::profile_files::Scratch::new());
        std::fs::write(folder.0.0.join(FILE), "1111 777 -1720 42 maximized\n").unwrap();
        let (mut app, id) = folder.opening(1.5, true, None);
        // Deliver creation, but report a desktop already maximized before
        // PostUpdate has ever seen normal bounds.
        app.world_mut().run_schedule(Update);
        let mut window = app.world_mut().get_mut::<Window>(id).unwrap();
        assert_eq!(window.internal.take_maximize_request(), Some(true));
        assert_eq!(window.position, WindowPosition::At(IVec2::new(-1720, 42)));
        assert_eq!(window.resolution.physical_size(), UVec2::new(1111, 777));
        fullscreen_round_trip(&folder, app, id);
    }

    fn fullscreen_round_trip(folder: &Folder, mut app: App, id: Entity) {
        use crate::window_mode::{self, Wanted};
        use bevy::ecs::system::RunSystemOnce;
        crate::clicks::testing::install(&mut app);
        app.init_resource::<window_mode::Windowed>();
        let mut window = app.world_mut().get_mut::<Window>(id).unwrap();
        window.position = WindowPosition::At(IVec2::new(-1932, -12));
        window.resolution.set_physical_resolution(1920, 1017);
        report(&mut app, Desktop::Maximized);
        app.insert_resource(window_mode::Asked(Some(Wanted::On)));
        app.world_mut()
            .run_system_once(window_mode::buttons)
            .unwrap();
        let mut window = app.world_mut().get_mut::<Window>(id).unwrap();
        assert_eq!(
            window.mode,
            WindowMode::BorderlessFullscreen(bevy::window::MonitorSelection::Current)
        );
        window.position = WindowPosition::At(IVec2::new(-1920, 0));
        window.resolution.set_physical_resolution(1920, 1080);
        report(&mut app, Desktop::Normal);
        app.insert_resource(window_mode::Asked(Some(Wanted::Off)));
        app.world_mut()
            .run_system_once(window_mode::buttons)
            .unwrap();
        let mut window = app.world_mut().get_mut::<Window>(id).unwrap();
        assert_eq!(window.mode, WindowMode::Windowed);
        assert_eq!(window.position, WindowPosition::At(IVec2::new(-1720, 42)));
        assert_eq!(window.resolution.physical_size(), UVec2::new(1111, 777));
        assert_eq!(window.internal.take_maximize_request(), Some(true));
        // Native fullscreen is still active until the backend handles the request.
        report(&mut app, Desktop::Suspended);
        assert_eq!(
            std::fs::read_to_string(folder.0.0.join(FILE)).unwrap(),
            "1111 777 -1720 42 maximized\n"
        );
    }
}
