//! Building every installed zone's navigation mesh from the login screen,
//! while the `navmesh` switch is on: one button of ours, **Build navmeshes**,
//! that builds the zones whose meshes aren't kept yet, in zone-number order,
//! into the cache zone entry reads, and a line counting them. No game runs
//! beside it, so it takes all of the machine but one core, for a few zones at
//! once. Pressing it again stops the batch, as does a world connection, so
//! zone entry's own build never competes with it; every zone finished is
//! kept, and the next press carries on from there.
//!
//! A zone whose files this client can't read can't be entered either, so
//! it has no mesh to build: it leaves the count and is no failure.
//!
//! Every mesh is built on the player's own PC from their own installed
//! files; nothing is sent to any server.
use crate::{
    login::{FrontEnd, Screen},
    online::OnlineState,
};
use bevy::ecs::schedule::ScheduleConfigs;
use bevy::ecs::system::ScheduleSystem;
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, TaskPool, block_on, poll_once};
use eq_client_assets::ZoneLayout;
use eq_client_core::movement::navmesh::{Settings, cache};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// The highest zone number the zone table names.
const HIGHEST_ZONE: u32 = 999;

#[cfg(test)]
mod eqg_tests;

/// The login screen's button of ours, which starts or stops the batch.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Toggle;

/// The zones a batch builds, and how it builds one.
pub(crate) trait Zones: Send + Sync + 'static {
    /// The zones there are to build, in the order they are built.
    fn list(&self) -> Vec<String>;
    /// Whether `zone`'s mesh is kept already.
    fn held(&self, zone: &str) -> Held;
    /// How many threads a batch may take.
    fn threads(&self) -> usize;
    /// Builds and keeps `zone`'s mesh on so many threads, unless `cancel` is
    /// set first.
    fn build(&self, zone: &str, threads: usize, cancel: &AtomicBool) -> Built;
}

/// Threads each zone of a batch is given, at least, where there are enough:
/// reading a zone, joining its tiles and keeping its mesh take one thread
/// however many it has, so past a few threads another zone is worth more.
const THREADS_A_ZONE: usize = 4;
/// The most zones built at once, each with its ground in memory.
const ZONES_AT_ONCE: usize = 6;

/// What there is of one zone before a batch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Held {
    /// Its mesh is kept.
    Kept,
    /// Its mesh is still to build.
    Missing,
    /// Its files can't be read, so there is no mesh to build.
    Unread,
}

/// How building one zone ended.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Built {
    /// Its mesh is kept.
    Kept,
    /// Its files couldn't be read, for this reason: there is no zone to
    /// build a mesh of.
    Unread(String),
    /// Its mesh couldn't be built or kept, for this reason.
    Failed(String),
    /// The batch was stopped first; nothing of it is kept.
    Stopped,
}

/// The batch, offered while the `navmesh` switch is on.
#[derive(Resource)]
pub(crate) struct NavmeshPrebuild {
    zones: Arc<dyn Zones>,
    state: State,
    /// The zones the last batch couldn't build.
    failed: usize,
}

enum State {
    /// Not counted yet: the count is first read when the login screen
    /// shows.
    Uncounted,
    Counting(Task<Counted>),
    Idle(Counted),
    Building(Batch),
}

/// The zones there are to read, and those whose meshes aren't kept.
struct Counted {
    total: usize,
    missing: Vec<String>,
}

struct Batch {
    total: usize,
    progress: Arc<Progress>,
    /// Set by Stop or a world connection; the build stops at its next tile.
    cancel: Arc<AtomicBool>,
    started: Instant,
    /// The zones still not kept once it ends.
    task: Task<Vec<String>>,
}

/// How far a batch has got, as its task goes.
#[derive(Default)]
struct Progress {
    done: AtomicUsize,
    failed: AtomicUsize,
    /// The zones found unreadable, which leave the batch's total.
    unread: AtomicUsize,
    /// The zones being built, in order.
    current: Mutex<Vec<String>>,
}

/// Offers the batch on the login screen while the switch is on, where
/// there is an installation to read and a settings folder to keep the
/// meshes in.
pub(super) fn offer(mut commands: Commands, settings: Res<crate::ViewerSettings>) {
    let config = &settings.0;
    if let (true, Some(installation), Some(directory)) = (
        config.navmesh,
        config.eq_directory.clone(),
        config.settings_directory.clone(),
    ) {
        commands.insert_resource(NavmeshPrebuild::installed(
            installation,
            directory,
            config.installed_client,
        ));
    }
}

/// The batch's presses, then its tasks, while it is offered.
pub(super) fn run_batch() -> ScheduleConfigs<ScheduleSystem> {
    (press, poll)
        .chain()
        .run_if(resource_exists::<NavmeshPrebuild>)
}

impl NavmeshPrebuild {
    /// The batch over the zones in `installation`, kept under
    /// `settings_directory`.
    pub(crate) fn installed(
        installation: PathBuf,
        settings_directory: PathBuf,
        client: eq_client_assets::ui::InstalledClient,
    ) -> Self {
        Self::over(Arc::new(Installed {
            installation,
            directory: settings_directory,
            client,
        }))
    }

    fn over(zones: Arc<dyn Zones>) -> Self {
        Self {
            zones,
            state: State::Uncounted,
            failed: 0,
        }
    }

    /// The button's words.
    pub(crate) fn label(&self) -> &'static str {
        if self.building() {
            "Stop"
        } else {
            "Build navmeshes"
        }
    }

    /// Whether pressing the button does anything: it stops a batch, or
    /// starts one with zones still to build.
    pub(crate) fn usable(&self) -> bool {
        match &self.state {
            State::Building(_) => true,
            State::Idle(counted) => !counted.missing.is_empty(),
            State::Uncounted | State::Counting(_) => false,
        }
    }

    /// The line under the button, such as `Navmeshes: 38 / 211 zones
    /// (building ecommons and 2 more), 2 failed`.
    pub(crate) fn line(&self) -> String {
        let (done, total, building, failed) = match &self.state {
            State::Uncounted | State::Counting(_) => return "Navmeshes: counting zones".to_owned(),
            State::Idle(counted) => (
                counted.total - counted.missing.len(),
                counted.total,
                Vec::new(),
                self.failed,
            ),
            State::Building(batch) => (
                batch.progress.done.load(Ordering::Relaxed),
                batch.total - batch.progress.unread.load(Ordering::Relaxed),
                eq_client_core::locks::lock(&batch.progress.current).clone(),
                batch.progress.failed.load(Ordering::Relaxed),
            ),
        };
        let building = building.split_first().map(|(zone, more)| {
            let more = (!more.is_empty()).then(|| format!(" and {} more", more.len()));
            format!(" (building {zone}{})", more.unwrap_or_default())
        });
        let failed = (failed > 0).then(|| format!(", {failed} failed"));
        format!(
            "Navmeshes: {done} / {total} zones{}{}",
            building.unwrap_or_default(),
            failed.unwrap_or_default()
        )
    }

    /// What the button and the line show, which draws the login screen
    /// again when it changes.
    pub(crate) fn appearance(&self) -> String {
        format!("{}:{}:{}", self.label(), self.usable(), self.line())
    }

    fn building(&self) -> bool {
        matches!(self.state, State::Building(_))
    }

    /// Starts counting the kept zones, off the frame, if they aren't yet.
    fn count(&mut self) {
        if matches!(self.state, State::Uncounted) {
            let zones = Arc::clone(&self.zones);
            self.state = State::Counting(spawn(move || {
                let mut counted = Counted {
                    total: 0,
                    missing: Vec::new(),
                };
                for zone in zones.list() {
                    match zones.held(&zone) {
                        Held::Kept => counted.total += 1,
                        Held::Missing => {
                            counted.total += 1;
                            counted.missing.push(zone);
                        }
                        Held::Unread => debug!(zone, "Navmesh prebuild leaves out an unread zone"),
                    }
                }
                counted
            }));
        }
    }

    /// Starts building the zones not kept yet.
    fn start(&mut self) {
        let State::Idle(counted) = std::mem::replace(&mut self.state, State::Uncounted) else {
            return;
        };
        let missing = counted.missing.len();
        let progress = Arc::new(Progress {
            done: AtomicUsize::new(counted.total - counted.missing.len()),
            ..default()
        });
        let cancel = Arc::new(AtomicBool::new(false));
        let task = {
            let (zones, progress, cancel) = (
                Arc::clone(&self.zones),
                Arc::clone(&progress),
                Arc::clone(&cancel),
            );
            spawn(move || run(&*zones, &counted.missing, &progress, &cancel))
        };
        info!(zones = counted.total, missing, "Navmesh prebuild started");
        self.state = State::Building(Batch {
            total: counted.total,
            progress,
            cancel,
            started: Instant::now(),
            task,
        });
    }

    /// Stops a batch under way at its next tile; it keeps every zone
    /// finished.
    fn stop(&self) {
        if let State::Building(batch) = &self.state {
            batch.cancel.store(true, Ordering::Relaxed);
        }
    }
}

/// One task that runs its own threads, so the tiles don't crowd out the
/// pool's other work.
fn spawn<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Task<T> {
    AsyncComputeTaskPool::get_or_init(TaskPool::new).spawn(async move { work() })
}

/// Builds `missing` in order, a few at once, counting each into `progress`,
/// until `cancel` is set; the zones still not kept.
fn run(
    zones: &dyn Zones,
    missing: &[String],
    progress: &Progress,
    cancel: &AtomicBool,
) -> Vec<String> {
    let threads = zones.threads().max(1);
    let workers = (threads / THREADS_A_ZONE)
        .clamp(1, ZONES_AT_ONCE)
        .min(missing.len());
    let next = AtomicUsize::new(0);
    let kept: Vec<AtomicBool> = missing.iter().map(|_| AtomicBool::new(false)).collect();
    let work = || {
        while !cancel.load(Ordering::Relaxed) {
            let at = next.fetch_add(1, Ordering::Relaxed);
            let Some(zone) = missing.get(at) else {
                break;
            };
            // The last zones share out the threads of the ones that are done.
            let beside = (missing.len() - at).min(workers);
            eq_client_core::locks::lock(&progress.current).push(zone.clone());
            let settled = build(zones, zone, threads.div_ceil(beside), progress, cancel);
            kept[at].store(settled, Ordering::Relaxed);
            eq_client_core::locks::lock(&progress.current).retain(|other| other != zone);
        }
    };
    std::thread::scope(|scope| {
        for _ in 1..workers {
            scope.spawn(work);
        }
        work();
    });
    missing
        .iter()
        .zip(kept)
        .filter(|(_, kept)| !kept.load(Ordering::Relaxed))
        .map(|(zone, _)| zone.clone())
        .collect()
}

/// Builds one zone of a batch and counts how it ended. False while it is still
/// to build.
fn build(
    zones: &dyn Zones,
    zone: &str,
    threads: usize,
    progress: &Progress,
    cancel: &AtomicBool,
) -> bool {
    // A zone that panics on the way is one that failed, not the end of the
    // batch.
    let built = catch_unwind(AssertUnwindSafe(|| zones.build(zone, threads, cancel)))
        .unwrap_or_else(|_| Built::Failed("panicked".to_owned()));
    match built {
        Built::Kept => {
            progress.done.fetch_add(1, Ordering::Relaxed);
            true
        }
        Built::Unread(reason) => {
            info!(
                zone,
                reason, "Navmesh prebuild left out a zone it can't read"
            );
            progress.unread.fetch_add(1, Ordering::Relaxed);
            true
        }
        Built::Failed(reason) => {
            warn!(zone, reason, "Navmesh prebuild failed");
            progress.failed.fetch_add(1, Ordering::Relaxed);
            false
        }
        Built::Stopped => false,
    }
}

/// Starts or stops the batch as its button is clicked.
fn press(mut prebuild: ResMut<NavmeshPrebuild>, buttons: crate::clicks::Clicks<Toggle>) {
    if !prebuild.usable() || !buttons.any() {
        return;
    }
    if prebuild.building() {
        prebuild.stop();
    } else {
        prebuild.start();
    }
}

/// Counts the kept zones when the login screen first shows, stops the
/// batch when a world connection starts, and takes a count or a batch once
/// it ends.
fn poll(mut prebuild: ResMut<NavmeshPrebuild>, (front, online): (Res<FrontEnd>, Res<OnlineState>)) {
    match front.screen(&online) {
        Screen::Login => prebuild.count(),
        Screen::Servers => (),
        Screen::Characters | Screen::World => prebuild.stop(),
    }
    let prebuild = &mut *prebuild;
    match &mut prebuild.state {
        State::Counting(task) => {
            if let Some(counted) = block_on(poll_once(task)) {
                prebuild.state = State::Idle(counted);
            }
        }
        State::Building(batch) => {
            if let Some(missing) = block_on(poll_once(&mut batch.task)) {
                let failed = batch.progress.failed.load(Ordering::Relaxed);
                let unread = batch.progress.unread.load(Ordering::Relaxed);
                let total = batch.total - unread;
                info!(
                    built = batch.progress.done.load(Ordering::Relaxed),
                    zones = total,
                    failed,
                    unread,
                    stopped = batch.cancel.load(Ordering::Relaxed),
                    seconds = %format!("{:.1}", batch.started.elapsed().as_secs_f32()),
                    "Navmesh prebuild done"
                );
                prebuild.failed = failed;
                prebuild.state = State::Idle(Counted { total, missing });
            }
        }
        State::Uncounted | State::Idle(_) => (),
    }
}

/// The zones of an installation: those of the zone table whose archive it
/// holds, kept under the settings directory. The batch runs before a
/// character, whose options choose the layout, so it takes the default one;
/// a zone entered in the other builds its mesh then.
struct Installed {
    installation: PathBuf,
    directory: PathBuf,
    /// The installation's generation, whose headroom test the mesh keeps.
    client: eq_client_assets::ui::InstalledClient,
}

impl Installed {
    /// The settings zone entry builds with.
    fn settings(&self) -> Settings {
        crate::zone_navmesh::settings(self.client, eq_client_assets::scale::ZoneScale::default())
    }
}

impl Zones for Installed {
    fn list(&self) -> Vec<String> {
        installed_zones(&self.installation)
    }

    fn held(&self, zone: &str) -> Held {
        let kept = |kept: bool| if kept { Held::Kept } else { Held::Missing };
        let Ok(source) =
            eq_client_assets::zone_source(&self.installation, zone, ZoneLayout::default())
        else {
            return Held::Unread;
        };
        if !source.requires_geometry_key() {
            return kept(cache::present(&self.directory, zone, &self.settings()));
        }
        let asset = match eq_client_assets::load_zone_collision(&self.installation, zone) {
            Ok(asset) => asset,
            Err(error) if refused(source.is_eqg(), &error) => return Held::Unread,
            // Its build says what went wrong.
            Err(_) => return Held::Missing,
        };
        let triangles = crate::collision_triangles(&asset);
        let world = crate::collision_world(&asset, triangles.clone(), None);
        kept(
            cache::load(
                &self.directory,
                zone,
                &triangles,
                world.as_ref(),
                &self.settings(),
            )
            .is_some_and(|mesh| mesh.polygon_count() > 0 && !mesh.incomplete()),
        )
    }

    fn threads(&self) -> usize {
        std::thread::available_parallelism().map_or(1, |cores| cores.get() - 1)
    }

    fn build(&self, zone: &str, threads: usize, cancel: &AtomicBool) -> Built {
        let started = Instant::now();
        let asset = match eq_client_assets::load_zone_collision(&self.installation, zone) {
            Ok(asset) => asset,
            Err(error) => {
                let eqg =
                    eq_client_assets::zone_source(&self.installation, zone, ZoneLayout::default())
                        .is_ok_and(|source| source.is_eqg());
                return if refused(eqg, &error) {
                    Built::Unread(error.to_string())
                } else {
                    Built::Failed(error.to_string())
                };
            }
        };
        let triangles = crate::collision_triangles(&asset);
        let world = crate::collision_world(&asset, triangles.clone(), None);
        let settings = self.settings();
        let Some(loaded) = cache::load_or_build(
            Some(&self.directory),
            zone,
            &triangles,
            world.as_ref(),
            &settings,
            threads,
            cancel,
        ) else {
            return Built::Stopped;
        };
        crate::zone_navmesh::report(zone, (started, threads), &loaded, settings.sizes);
        if loaded.mesh.polygon_count() == 0 || loaded.mesh.incomplete() {
            return Built::Failed("empty or incomplete walkable coverage".to_owned());
        }
        match &loaded.cached {
            Ok(_) => Built::Kept,
            Err(error) => Built::Failed(error.to_string()),
        }
    }
}

/// Whether a zone's load `error` is the reader refusing a file form it
/// doesn't take, which only the newer EQG archives meet: such a zone can't
/// be entered, so it has no mesh to build. A classic zone that won't load,
/// or an archive that won't open, is a fault to show instead.
fn refused(eqg: bool, error: &eq_client_assets::LoadError) -> bool {
    eqg && !matches!(error, eq_client_assets::LoadError::OpenArchive { .. })
}

/// The zone table's installed ordinary archive candidates, in zone-number
/// order. Selection is shared with the loader; decoding can still refuse a
/// malformed or unsupported candidate. Mixed archives count only once.
pub(crate) fn installed_zones(installation: &Path) -> Vec<String> {
    (0..=HIGHEST_ZONE)
        .filter_map(eq_client_core::zones::short_name)
        .filter(|name| {
            eq_client_assets::zone_source(installation, name, ZoneLayout::default())
                .is_ok_and(|source| source.path().is_file())
        })
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controls_base::Interaction;
    use std::collections::HashSet;

    /// Zones that build at once, save those named failing; `held` holds
    /// each build until the test lets it go.
    struct Fake {
        zones: Vec<&'static str>,
        kept: Mutex<HashSet<String>>,
        failing: HashSet<&'static str>,
        /// The zones whose files can't be read: `early` ones are known so
        /// at the count, the others only once a build tries them.
        unread: HashSet<&'static str>,
        early: bool,
        held: Mutex<bool>,
        tried: AtomicUsize,
        threads: usize,
        /// The threads each build was given.
        given: Mutex<Vec<usize>>,
    }

    impl Fake {
        fn new(zones: &[&'static str], kept: &[&str], failing: &[&'static str]) -> Arc<Self> {
            Arc::new(Self {
                zones: zones.to_vec(),
                kept: Mutex::new(kept.iter().map(|zone| (*zone).to_owned()).collect()),
                failing: failing.iter().copied().collect(),
                unread: HashSet::new(),
                early: false,
                held: Mutex::new(false),
                tried: AtomicUsize::new(0),
                threads: 1,
                given: Mutex::default(),
            })
        }

        /// Keeps every build under way until the hold is dropped.
        fn hold(&self) -> Hold<'_> {
            *self.held.lock().unwrap() = true;
            Hold(self)
        }
    }

    /// Lets the builds go when it is dropped, so a test that fails doesn't
    /// leave one that never ends on the pool every test shares.
    struct Hold<'a>(&'a Fake);

    impl Drop for Hold<'_> {
        fn drop(&mut self) {
            *eq_client_core::locks::lock(&self.0.held) = false;
        }
    }

    impl Zones for Fake {
        fn list(&self) -> Vec<String> {
            self.zones.iter().map(|zone| (*zone).to_owned()).collect()
        }

        fn held(&self, zone: &str) -> Held {
            if self.early && self.unread.contains(zone) {
                Held::Unread
            } else if self.kept.lock().unwrap().contains(zone) {
                Held::Kept
            } else {
                Held::Missing
            }
        }

        fn threads(&self) -> usize {
            self.threads
        }

        fn build(&self, zone: &str, threads: usize, cancel: &AtomicBool) -> Built {
            self.given.lock().unwrap().push(threads);
            self.tried.fetch_add(1, Ordering::Relaxed);
            while *self.held.lock().unwrap() {
                if cancel.load(Ordering::Relaxed) {
                    return Built::Stopped;
                }
                std::thread::yield_now();
            }
            if self.unread.contains(zone) {
                return Built::Unread("no such file form".to_owned());
            }
            if self.failing.contains(zone) {
                return Built::Failed("no floor".to_owned());
            }
            self.kept.lock().unwrap().insert(zone.to_owned());
            Built::Kept
        }
    }

    fn app(zones: Arc<Fake>) -> App {
        let mut app = App::new();
        app.insert_resource(FrontEnd::default())
            .insert_resource(OnlineState::new(true))
            .insert_resource(NavmeshPrebuild::over(zones))
            .add_systems(Update, run_batch());
        crate::clicks::testing::install(&mut app);
        app
    }

    fn line(app: &App) -> String {
        app.world().resource::<NavmeshPrebuild>().line()
    }

    /// Runs frames until `done` holds of the batch.
    fn until(app: &mut App, done: impl Fn(&NavmeshPrebuild) -> bool) {
        let started = Instant::now();
        while !done(app.world().resource::<NavmeshPrebuild>()) {
            assert!(started.elapsed().as_secs() < 30, "{}", line(app));
            app.update();
        }
    }

    fn idle(prebuild: &NavmeshPrebuild) -> bool {
        matches!(prebuild.state, State::Idle(_))
    }

    fn press(app: &mut App) {
        let button = app.world_mut().spawn((Toggle, Interaction::None)).id();
        crate::clicks::testing::click(app, button);
        app.world_mut().entity_mut(button).despawn();
    }

    #[test]
    fn the_batch_is_offered_only_with_the_switch_on_and_somewhere_to_keep_meshes() {
        let offered = |navmesh: bool, folders: bool| {
            let mut app = App::new();
            let folder = folders.then(|| std::env::temp_dir().join("eq-prebuild-offer"));
            app.insert_resource(crate::ViewerSettings(crate::ViewerConfig {
                navmesh,
                eq_directory: folder.clone(),
                settings_directory: folder,
                ..crate::ViewerConfig::default()
            }))
            .add_systems(Startup, offer);
            app.update();
            app.world().contains_resource::<NavmeshPrebuild>()
        };
        assert!(offered(true, true));
        assert!(!offered(false, true));
        assert!(!offered(true, false));
    }

    #[test]
    fn the_login_screen_counts_the_kept_zones_then_builds_the_rest_in_turn() {
        let zones = Fake::new(&["qeynos", "ecommons", "thurgadina"], &["qeynos"], &[]);
        let mut app = app(Arc::clone(&zones));
        assert_eq!(line(&app), "Navmeshes: counting zones");
        until(&mut app, idle);
        assert_eq!(line(&app), "Navmeshes: 1 / 3 zones");
        let prebuild = app.world().resource::<NavmeshPrebuild>();
        assert_eq!(
            (prebuild.label(), prebuild.usable()),
            ("Build navmeshes", true)
        );
        let hold = zones.hold();
        press(&mut app);
        assert_eq!(app.world().resource::<NavmeshPrebuild>().label(), "Stop");
        drop(hold);
        until(&mut app, idle);
        assert_eq!(line(&app), "Navmeshes: 3 / 3 zones");
        // Only the missing zones were built, and none is left to press for.
        assert_eq!(zones.tried.load(Ordering::Relaxed), 2);
        assert!(!app.world().resource::<NavmeshPrebuild>().usable());
    }

    #[test]
    fn a_zone_that_fails_is_counted_and_the_rest_go_on() {
        let zones = Fake::new(&["a", "b", "c"], &[], &["b"]);
        let mut app = app(Arc::clone(&zones));
        until(&mut app, idle);
        press(&mut app);
        until(&mut app, idle);
        assert_eq!(line(&app), "Navmeshes: 2 / 3 zones, 1 failed");
        // The failed zone is tried again on the next press.
        assert!(app.world().resource::<NavmeshPrebuild>().usable());
    }

    /// A batch over `a`, `b` and `c` with `b` unreadable, known so at the
    /// count or only at its build.
    fn with_an_unread_zone(early: bool) -> Arc<Fake> {
        Arc::new(Fake {
            unread: HashSet::from(["b"]),
            early,
            ..Arc::into_inner(Fake::new(&["a", "b", "c"], &[], &[])).unwrap()
        })
    }

    #[test]
    fn a_zone_whose_files_cant_be_read_leaves_the_count_and_is_no_failure() {
        // Known at the count, it is never counted or tried.
        let zones = with_an_unread_zone(true);
        let mut app = app(Arc::clone(&zones));
        until(&mut app, idle);
        assert_eq!(line(&app), "Navmeshes: 0 / 2 zones");
        press(&mut app);
        until(&mut app, idle);
        assert_eq!(line(&app), "Navmeshes: 2 / 2 zones");
        assert_eq!(zones.tried.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn a_zone_found_unreadable_at_its_build_leaves_the_count_then() {
        let mut app = app(with_an_unread_zone(false));
        until(&mut app, idle);
        assert_eq!(line(&app), "Navmeshes: 0 / 3 zones");
        press(&mut app);
        until(&mut app, idle);
        // No failure, and nothing is left to press for.
        assert_eq!(line(&app), "Navmeshes: 2 / 2 zones");
        assert!(!app.world().resource::<NavmeshPrebuild>().usable());
    }

    #[test]
    fn stop_keeps_the_finished_zones_and_the_next_press_carries_on() {
        let zones = Fake::new(&["a", "b", "c"], &[], &[]);
        let mut app = app(Arc::clone(&zones));
        until(&mut app, idle);
        let hold = zones.hold();
        press(&mut app);
        until(&mut app, |prebuild| {
            prebuild.line().contains("(building a)")
        });
        assert_eq!(line(&app), "Navmeshes: 0 / 3 zones (building a)");
        press(&mut app);
        until(&mut app, idle);
        // Stopped mid-zone, it kept nothing of it and tried no other.
        assert_eq!(line(&app), "Navmeshes: 0 / 3 zones");
        assert_eq!(zones.tried.load(Ordering::Relaxed), 1);
        drop(hold);
        press(&mut app);
        until(&mut app, idle);
        assert_eq!(line(&app), "Navmeshes: 3 / 3 zones");
    }

    #[test]
    fn many_cores_build_several_zones_at_once_and_a_stop_ends_them_all() {
        let zones = Arc::new(Fake {
            threads: 11,
            ..Arc::into_inner(Fake::new(&["a", "b", "c"], &[], &[])).unwrap()
        });
        let mut app = app(Arc::clone(&zones));
        until(&mut app, idle);
        let hold = zones.hold();
        press(&mut app);
        // A zone is named just before its build begins.
        until(&mut app, |prebuild| {
            prebuild.line().ends_with(" and 1 more)") && zones.given.lock().unwrap().len() == 2
        });
        assert_eq!(zones.given.lock().unwrap()[..], [6, 6]);
        press(&mut app);
        until(&mut app, idle);
        assert_eq!(line(&app), "Navmeshes: 0 / 3 zones");
        assert_eq!(zones.tried.load(Ordering::Relaxed), 2);
        drop(hold);
        press(&mut app);
        until(&mut app, idle);
        assert_eq!(line(&app), "Navmeshes: 3 / 3 zones");
        assert_eq!(zones.tried.load(Ordering::Relaxed), 5);
    }

    #[test]
    fn a_world_connection_stops_the_batch() {
        let zones = Fake::new(&["a", "b"], &[], &[]);
        let mut app = app(Arc::clone(&zones));
        until(&mut app, idle);
        let _hold = zones.hold();
        press(&mut app);
        until(&mut app, |prebuild| prebuild.line().contains("building"));
        // The offline viewer stands for a zone being shown.
        app.insert_resource(OnlineState::new(false));
        until(&mut app, idle);
        assert_eq!(line(&app), "Navmeshes: 0 / 2 zones");
    }

    #[test]
    fn the_installed_zones_are_the_tables_with_an_archive_in_zone_order() {
        let folder =
            std::env::temp_dir().join(format!("eq-client-installed-zones-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for file in [
            "ecommons.s3d",
            "qeynos.s3d",
            "ecommons_obj.s3d",
            "nowhere.s3d",
            "bazaar.eqg",
            "poknowledge.eqg",
        ] {
            std::fs::write(folder.join(file), b"").unwrap();
        }
        // Qeynos is zone 1, East Commons 22; an archive the table doesn't
        // name is no zone. A zone installed only as an EQG is a candidate
        // like any other, whatever its name; reading it can still refuse it.
        let all = ["qeynos", "ecommons", "bazaar", "poknowledge"];
        assert_eq!(installed_zones(&folder), all);
        std::fs::write(folder.join("bazaar.s3d"), b"").unwrap();
        assert_eq!(installed_zones(&folder), all);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
