//! The shown zone's navigation mesh, read from the cache or built off the
//! frame at zone entry while the `navmesh` switch is on (the default). A
//! scripted walk plans over it once it is ready, and says why when it plans
//! on the grid instead.
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, TaskPool, block_on, poll_once};
use eq_client_assets::ZoneLayout;
use eq_client_assets::falls::Headroom;
use eq_client_core::movement::CollisionWorld;
use eq_client_core::movement::navmesh::{self, Settings, SizedMeshes, cache};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

/// More refused tiles than this are summed up by reason, not listed.
const LISTED_REFUSALS: usize = 10;

#[cfg(test)]
mod lifecycle;

#[cfg(test)]
mod profiles;

/// Starts the shown zone's mesh, empty; its poll runs each frame. With the
/// switch off, startup says so, since every scripted walk then plans on the
/// grid.
pub fn install(app: &mut App, enabled: bool) {
    app.insert_resource(ZoneNavMesh {
        enabled,
        ..ZoneNavMesh::default()
    })
    .add_systems(
        Update,
        (refresh, poll)
            .chain()
            .in_set(eq_client_state::Stage::Scene),
    );
    if !enabled {
        app.add_systems(Startup, || {
            warn!(
                "Navigation meshes are off (--no-navmesh): scripted walks plan with grid search only"
            );
        });
    }
}

/// The shown zone's mesh once it is ready, and the build or read making it.
#[derive(Resource, Default)]
pub struct ZoneNavMesh {
    /// Whether zone entry reads or builds a mesh at all.
    enabled: bool,
    /// The mesh, split for its walker sizes.
    mesh: Option<SizedMeshes>,
    making: Option<Making>,
    source: Option<Source>,
    generation: u64,
    failure: Option<&'static str>,
    summary: Option<Summary>,
}

struct Summary {
    source: &'static str,
    polygons: usize,
    islands: usize,
    incomplete: bool,
}

/// Retain shared build inputs so a late zone-header scale changes both the
/// mesh and its cache identity, rather than keeping an under-filtered mesh.
#[derive(Clone)]
struct Source {
    zone: String,
    /// The name its mesh is kept under.
    kept_as: String,
    triangles: Arc<Vec<[[f32; 3]; 3]>>,
    world: Option<CollisionWorld>,
    directory: Option<PathBuf>,
    settings: Settings,
}

/// Why a walk plans on the grid rather than the zone's mesh.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridReason {
    /// The client was started with `--no-navmesh`.
    Disabled,
    /// The zone's mesh is still being read or built.
    Building,
    /// No mesh was started for this zone, or its build was stopped.
    Missing,
    /// No profile covers the walker's drawn size, capsule and standing room.
    TooTall,
    /// The current build failed or produced no walkable polygons.
    Failed,
    /// The selected size has no walkable polygons in this mesh.
    NoFloor,
}

impl GridReason {
    /// The reason as the log and the script's events name it.
    pub const fn describe(self) -> &'static str {
        match self {
            Self::Disabled => "navigation meshes are off (--no-navmesh)",
            Self::Building => "the zone's navigation mesh is still being built",
            Self::Missing => "this zone has no navigation mesh",
            Self::TooTall => "no navigation mesh profile fits this body's size and headroom",
            Self::Failed => "the current zone navigation mesh failed to load or build",
            Self::NoFloor => "the navigation mesh has no floor for this character size",
        }
    }
}

struct Making {
    zone: String,
    generation: u64,
    started: Instant,
    /// Set on leaving the zone; the build's threads stop at their next tile.
    cancel: Arc<AtomicBool>,
    task: Task<Finished>,
}

/// A read or build as its task leaves it: split for the walker sizes and
/// logged, so the frame that takes it only stores it. Splitting a large
/// zone's mesh rebuilds it once per size, which on the frame held one
/// frame for a quarter of a second (review doc issue 5).
enum Finished {
    /// The mesh, split, and what the status reports of it.
    Ready(SizedMeshes, Summary),
    /// Why there is none.
    Failed(&'static str),
}

/// What a finished read or build leaves, once its task has split and
/// logged it: `loaded` for the walker `sizes`, for `zone`, read or built
/// since `started` on `threads` threads.
fn finished(
    zone: &str,
    (started, threads): (Instant, usize),
    loaded: Option<(cache::Loaded, [f32; 3])>,
) -> Finished {
    let Some((loaded, sizes)) = loaded else {
        warn!(zone, "Navmesh failed");
        return Finished::Failed("build failed or was cancelled");
    };
    if loaded.mesh.polygon_count() == 0 {
        warn!(zone, "Navmesh failed: no walkable polygons");
        return Finished::Failed("no walkable polygons");
    }
    report(zone, (started, threads), &loaded, sizes);
    let summary = Summary {
        source: if matches!(&loaded.source, cache::Source::Cache) {
            "cache"
        } else {
            "built"
        },
        polygons: loaded.mesh.polygon_count(),
        islands: loaded.mesh.island_count(),
        incomplete: loaded.mesh.incomplete(),
    };
    Finished::Ready(loaded.mesh.split(sizes), summary)
}

impl ZoneNavMesh {
    /// Use the build's actual clearance guarantees, while retaining the drawn
    /// size and native standing-room limits independently of collision height.
    pub fn walker_size(
        &self,
        body: eq_client_movement::PlayerBody,
        client: eq_client_assets::ui::InstalledClient,
    ) -> f32 {
        self.source.as_ref().map_or_else(
            || body.mesh_size(),
            |source| {
                profile_size(body, &source.settings, client.headroom()).unwrap_or(f32::INFINITY)
            },
        )
    }
    /// Replaces the started mesh's build settings.
    ///
    /// # Panics
    ///
    /// With no mesh started.
    #[cfg(any(test, feature = "testing"))]
    pub fn set_test_settings(&mut self, settings: Settings) {
        self.source.as_mut().unwrap().settings = settings;
    }
    /// Starts a build for `zone` that never finishes on its own.
    ///
    /// # Panics
    ///
    /// Never: the build it holds was just started.
    #[cfg(any(test, feature = "testing"))]
    pub fn hold_for_test(&mut self, zone: &str, triangles: Vec<[[f32; 3]; 3]>) {
        self.start(
            (zone, ZoneLayout::default()),
            triangles,
            None,
            None,
            Settings::sized(walker_sizes()),
        );
        let making = self.making.as_mut().unwrap();
        making.cancel.store(true, Ordering::Relaxed);
        making.cancel = Arc::new(AtomicBool::new(false));
        making.task =
            AsyncComputeTaskPool::get_or_init(TaskPool::new).spawn(std::future::pending());
    }

    /// Finishes the held build with `mesh`, as if read from the cache.
    ///
    /// # Panics
    ///
    /// With no build started.
    #[cfg(any(test, feature = "testing"))]
    pub fn complete_for_test(&mut self, mesh: Option<navmesh::NavMesh>) {
        let sizes = self.source.as_ref().unwrap().settings.sizes;
        let making = self.making.as_mut().unwrap();
        let (zone, started) = (making.zone.clone(), making.started);
        making.task = AsyncComputeTaskPool::get_or_init(TaskPool::new).spawn(async move {
            let loaded = mesh.map(|mesh| {
                (
                    cache::Loaded {
                        mesh,
                        source: cache::Source::Cache,
                        cached: Ok(0),
                    },
                    sizes,
                )
            });
            finished(&zone, (started, 1), loaded)
        });
    }

    /// Changes each time a different mesh is shown.
    #[must_use]
    pub const fn generation(&self) -> u64 {
        self.generation
    }

    /// The triangles `zone`'s mesh is built over, where it is the zone shown.
    #[must_use]
    pub fn floors(&self, zone: &str) -> Option<Arc<Vec<[[f32; 3]; 3]>>> {
        self.source
            .as_ref()
            .filter(|source| source.zone == zone)
            .map(|source| Arc::clone(&source.triangles))
    }

    /// Reads or builds `zone`'s mesh over `triangles`, its drops tried in
    /// the zone's `world` when there is one, keeping it under
    /// `settings_directory` when there is one. It is tagged for the three
    /// walker sizes.
    pub fn start(
        &mut self,
        (zone, layout): (&str, ZoneLayout),
        triangles: Vec<[[f32; 3]; 3]>,
        world: Option<CollisionWorld>,
        settings_directory: Option<PathBuf>,
        settings: Settings,
    ) {
        self.leave();
        if !self.enabled {
            return;
        }
        self.source = Some(Source {
            zone: zone.to_owned(),
            kept_as: layout.map_name(zone),
            triangles: Arc::new(triangles),
            world,
            directory: settings_directory,
            settings,
        });
        self.build();
    }

    fn build(&mut self) {
        let Some(source) = self.source.clone() else {
            return;
        };
        if let Some(making) = self.making.take() {
            making.cancel.store(true, Ordering::Relaxed);
        }
        drop_off_frame(self.mesh.take());
        self.summary = None;
        self.failure = None;
        self.generation = self.generation.wrapping_add(1);
        let cancel = Arc::new(AtomicBool::new(false));
        let threads = navmesh::build_threads();
        let started = Instant::now();
        let task = {
            let cancel = Arc::clone(&cancel);
            let source = source.clone();
            // One task that runs its own threads, so the tiles don't crowd
            // out the pool's other work. It splits and logs the mesh too,
            // so the frame that takes it does nothing heavy.
            AsyncComputeTaskPool::get_or_init(TaskPool::new).spawn(async move {
                let loaded = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    cache::load_or_build(
                        source.directory.as_deref(),
                        &source.kept_as,
                        &source.triangles,
                        source.world.as_ref(),
                        &source.settings,
                        threads,
                        &cancel,
                    )
                }))
                .ok()
                .flatten()
                .map(|loaded| (loaded, source.settings.sizes));
                // A zone left while it was read is nobody's: say nothing.
                if cancel.load(Ordering::Relaxed) {
                    return Finished::Failed("build failed or was cancelled");
                }
                finished(&source.zone, (started, threads), loaded)
            })
        };
        self.making = Some(Making {
            zone: source.zone,
            generation: self.generation,
            started,
            cancel,
            task,
        });
    }

    /// Drops the mesh, and stops a build in progress: it keeps nothing.
    pub fn leave(&mut self) {
        if let Some(making) = self.making.take() {
            making.cancel.store(true, Ordering::Relaxed);
        }
        drop_off_frame(self.mesh.take());
        self.source = None;
        self.summary = None;
        self.failure = None;
        self.generation = self.generation.wrapping_add(1);
    }

    /// The shown zone's mesh for a walker drawn `size` tall, once it is
    /// ready: the smallest of its sizes that fits the walker. Otherwise why
    /// it is unavailable, including a walker outside every profile.
    ///
    /// # Errors
    ///
    /// The reason no mesh fits the walker now.
    pub fn for_walker(&self, size: f32) -> Result<Arc<navmesh::NavMesh>, GridReason> {
        match &self.mesh {
            Some(mesh) => mesh
                .for_height(size)
                .ok_or(GridReason::TooTall)
                .and_then(|mesh| {
                    if mesh.polygon_count() == 0 {
                        Err(GridReason::NoFloor)
                    } else {
                        Ok(mesh)
                    }
                }),
            None if !self.enabled => Err(GridReason::Disabled),
            None if self.making.is_some() => Err(GridReason::Building),
            None if self.failure.is_some() => Err(GridReason::Failed),
            None => Err(GridReason::Missing),
        }
    }

    /// The mesh for a walker of `size` in `zone`.
    ///
    /// # Errors
    ///
    /// Says why no mesh for that zone and size is ready.
    pub fn for_zone_walker(
        &self,
        zone: &str,
        size: f32,
    ) -> Result<Arc<navmesh::NavMesh>, GridReason> {
        if self.enabled
            && self
                .source
                .as_ref()
                .is_none_or(|source| source.zone != zone)
        {
            return Err(GridReason::Missing);
        }
        self.for_walker(size)
    }

    /// The mesh's state for `zone` as script reports give it.
    #[must_use]
    pub fn status(&self, zone: &str, size: Option<f32>) -> serde_json::Value {
        let current = self
            .source
            .as_ref()
            .is_some_and(|source| source.zone == zone);
        let summary = current.then_some(self.summary.as_ref()).flatten();
        let phase = if !self.enabled {
            "disabled"
        } else if !current {
            "missing"
        } else if self.making.is_some() {
            "building"
        } else if self.failure.is_some() {
            "failed"
        } else if summary.is_some_and(|summary| summary.incomplete) {
            "partial"
        } else if summary.is_some() {
            "ready"
        } else {
            "missing"
        };
        let walker = size.map(|size| {
            self.for_zone_walker(zone, size)
                .map(|_| ())
                .map_err(GridReason::describe)
        });
        serde_json::json!({"zone":zone,"phase":phase,"ready":phase=="ready",
            "generation":self.generation,"source":summary.map(|s|s.source),
            "polygons":summary.map(|s|s.polygons),"islands":summary.map(|s|s.islands),
            "failure":current.then_some(self.failure).flatten(),
            "walker_ready":walker.as_ref().map(Result::is_ok),"walker_error":walker.and_then(Result::err),
            "elapsed_ms":current.then(|| self.making.as_ref().map(|m|m.started.elapsed().as_millis())).flatten()})
    }
}

fn profile_size(
    body: eq_client_movement::PlayerBody,
    settings: &Settings,
    headroom: Option<Headroom>,
) -> Option<f32> {
    // What the build tagged its sizes with, for this body.
    let room = headroom.map_or(body.height + settings.lift, |rule| {
        ducked_room(rule, settings, body.feet_offset)
    });
    let required = room + settings.cell_height;
    settings
        .sizes
        .iter()
        .enumerate()
        .find_map(|(index, &size)| {
            (size >= body.size && settings.clearance(index) >= required).then_some(size)
        })
}

/// Unknown headers use the unreduced, conservative settings. A later
/// header replaces a running build as well as an already loaded mesh.
fn refresh(
    mut navmesh: ResMut<ZoneNavMesh>,
    online: Option<Res<crate::online::OnlineState>>,
    viewer: Option<Res<eq_client_state::ViewerSettings>>,
) {
    let (Some(online), Some(viewer), Some(source)) = (online, viewer, navmesh.source.as_mut())
    else {
        return;
    };
    let wanted = settings(
        viewer.0.installed_client,
        eq_client_assets::scale::ZoneScale {
            classic_reduced: online
                .world()
                .classic_model_scale_flag()
                .is_some_and(|flag| flag != 0),
        },
    );
    if source.settings != wanted {
        source.settings = wanted;
        navmesh.build();
    } else if navmesh.mesh.is_none() && navmesh.making.is_none() && navmesh.failure.is_none() {
        navmesh.build();
    }
}

/// The heights of the three walker sizes: in each of
/// [`races::SIZE_GROUPS`], the tallest size its races are drawn at, by
/// `EQEmu`'s default sizes (dwarf 4, human 6, ogre 9). A walker's own drawn
/// size picks its mesh.
///
/// [`races::SIZE_GROUPS`]: eq_client_core::races::SIZE_GROUPS
pub fn walker_sizes() -> [f32; 3] {
    eq_client_core::races::walker_sizes(|race| eq_client_core::size_or_default(race, 0.0))
}

/// What a zone's mesh is built with for `client`: the three walker sizes,
/// each needing the room the generation's headroom test asks of it
/// ducked, with S the stand height a size is drawn at (Titanium
/// 0x48bb83, reads R1d and R49-9, with its 0.5 margin; checklist 6.504).
/// A walk ducks where it has no room upright, and a search prefers the ways
/// that have it. The mesh asks one cell height more than the
/// test: a span's headroom is counted in whole cells, so a span the voxel
/// rounding makes look up to a cell taller still never leads a walker to a
/// refused move (reviewer N1). In a zone whose header sets the classic model
/// scale flag, Titanium's S is 1/1.3 smaller, as the test's is (read R49-9f a);
/// Mac follows its own unshrunk model-scale policy. A mesh
/// built before the header is known (a prebuild, a select spot) asks the
/// larger room, which never leads a walker to a refused move either.
pub fn settings(
    client: eq_client_assets::ui::InstalledClient,
    zone: eq_client_assets::scale::ZoneScale,
) -> Settings {
    let sized = Settings {
        steps_over: client
            .falls()
            .and_then(|falls| falls.edge_lift)
            .map_or(0.0, |lift| lift.floor),
        ..Settings::sized(walker_sizes())
    };
    match client.headroom() {
        Some(rule) => {
            let guard = sized.cell_height;
            let stands = eq_client_core::races::walker_sizes(|race| {
                [0, 1]
                    .into_iter()
                    .map(|gender| {
                        eq_client_core::drawn_feet_offset(client.model_scale().drawn_scale(
                            race,
                            gender,
                            eq_client_core::size_or_default(race, 0.0),
                            zone,
                        ))
                    })
                    .fold(0.0_f32, f32::max)
            });
            Settings {
                room: stands.map(|stand| ducked_room(rule, &sized, stand) + guard),
                ..sized
            }
        }
        None => sized,
    }
}

/// The headroom a body that stands `stand` high passes in, ducked where the
/// program has it duck.
fn ducked_room(rule: Headroom, settings: &Settings, stand: f32) -> f32 {
    eq_client_core::movement::ducked_height(
        stand,
        rule.room(stand, true, false),
        eq_client_assets::falls::sphere_radius(stand),
        stand,
    ) + settings.lift
}

/// Frees `value` on the pool rather than the frame: a large zone's mesh
/// takes a while to free.
fn drop_off_frame<T: Send + 'static>(value: T) {
    AsyncComputeTaskPool::get_or_init(TaskPool::new)
        .spawn(async move { drop(value) })
        .detach();
}

/// Takes the mesh once its task has split and logged it. A stale one,
/// for a zone since left, is dropped off the frame too, by the pool.
fn poll(mut navmesh: ResMut<ZoneNavMesh>) {
    let Some(making) = navmesh.making.as_mut() else {
        return;
    };
    let Some(finished) = block_on(poll_once(&mut making.task)) else {
        return;
    };
    let making = navmesh.making.take().expect("polled above");
    let current = making.generation == navmesh.generation
        && navmesh
            .source
            .as_ref()
            .is_some_and(|source| source.zone == making.zone);
    if !current {
        drop_off_frame(finished);
        return;
    }
    match finished {
        Finished::Ready(mesh, summary) => {
            navmesh.summary = Some(summary);
            navmesh.mesh = Some(mesh);
        }
        Finished::Failed(why) => navmesh.failure = Some(why),
    }
}

/// Logs a mesh ready for `zone`, read or built since `started` on
/// `threads` threads, with what its build refused.
pub fn report(
    zone: &str,
    (started, threads): (Instant, usize),
    loaded: &cache::Loaded,
    sizes: [f32; 3],
) {
    let (source, tiles, refused, drop_seconds) = match &loaded.source {
        cache::Source::Cache => ("cache", None, &[][..], None),
        cache::Source::Built(report) => (
            "built",
            Some((report.tiles, report.measured)),
            &report.refused[..],
            Some(format!("{:.2}", report.drop_elapsed.as_secs_f32())),
        ),
    };
    let bytes = loaded.cached.as_ref().ok().copied();
    info!(
        zone = zone,
        source,
        seconds = %format!("{:.2}", started.elapsed().as_secs_f32()),
        threads,
        tiles = tiles.map(|(tiles, _)| tiles),
        measured_squares = tiles.map(|(_, measured)| measured),
        polygons = loaded.mesh.polygon_count(),
        islands = loaded.mesh.island_count(),
        failed_tiles = tiles.map(|_| refused.len()),
        drop_links = loaded.mesh.drop_links().count(),
        drop_seconds,
        bytes,
        sizes = ?sizes,
        complete = !loaded.mesh.incomplete(),
        "Navmesh loaded"
    );
    if loaded.mesh.polygon_count() == 0 {
        warn!(zone, "Navmesh failed: no walkable polygons");
    } else if loaded.mesh.incomplete() {
        warn!(zone, "Navmesh partial: some build coverage was refused");
    } else {
        info!(
            zone,
            polygons = loaded.mesh.polygon_count(),
            islands = loaded.mesh.island_count(),
            "Navmesh ready"
        );
    }
    if let Err(error) = &loaded.cached {
        warn!(zone = zone, %error, "Navmesh not kept");
    }
    if let cache::Source::Built(report) = &loaded.source {
        if report.refused_stretches > 0 {
            warn!(
                zone = zone,
                stretches = report.refused_stretches,
                "Navmesh ledge drops refused"
            );
        }
        if report.failed_hole_merges > 0 {
            warn!(
                zone = zone,
                holes = report.failed_hole_merges,
                merged = report.merged_holes,
                "Navmesh holes that couldn't be joined to their outlines"
            );
        }
        if report.deep_triangles > 0 {
            warn!(
                zone = zone,
                triangles = report.deep_triangles,
                "Navmesh triangles left out below the span limit"
            );
        }
        if refused.len() > LISTED_REFUSALS {
            for (reason, count) in report.refusals_by_reason() {
                warn!(zone = zone, count, reason, "Navmesh tiles refused");
            }
        } else {
            for tile in refused {
                warn!(
                    zone = zone,
                    tile = ?tile.tile,
                    step = tile.step,
                    reason = tile.reason.as_str(),
                    "Navmesh tile refused"
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_mesh_asks_each_size_for_the_room_its_program_ducks_in() {
        use eq_client_assets::{scale::ZoneScale, ui::InstalledClient};
        let titanium = settings(InstalledClient::Titanium, ZoneScale::default());
        let eqmac = settings(InstalledClient::EqMac, ZoneScale::default());
        // A zone with the classic model scale flag asks 1/1.3 of S (R49-9f).
        let reduced = settings(
            InstalledClient::Titanium,
            ZoneScale {
                classic_reduced: true,
            },
        );
        assert_eq!(
            eqmac,
            settings(
                InstalledClient::EqMac,
                ZoneScale {
                    classic_reduced: true
                }
            )
        );
        assert_eq!(titanium.sizes, walker_sizes());
        // Only Titanium's program raises a walking body over what is low.
        assert!((titanium.steps_over - 1.9).abs() < 1e-6 && eqmac.steps_over == 0.0);
        let alike = Settings {
            steps_over: titanium.steps_over,
            room: titanium.room,
            ..eqmac
        };
        assert_eq!(alike, titanium);
        for (index, size) in walker_sizes().into_iter().enumerate() {
            let stand = eq_client_core::drawn_feet_offset(size * 0.2);
            let guard = titanium.cell_height;
            // Titanium's test asks S + 1 and its margin, Mac's S and its.
            assert!((titanium.clearance(index) - (stand + 1.5 + guard)).abs() < 1e-5);
            let mac = 0.5_f32.max(eq_client_assets::falls::sphere_radius(stand));
            assert!((eqmac.clearance(index) - (stand + mac + guard)).abs() < 1e-5);
            let small = eq_client_core::drawn_feet_offset(size * 0.2 / 1.3);
            assert!((reduced.clearance(index) - (small + 1.5 + guard)).abs() < 1e-5);
        }
    }

    use super::*;

    fn floor() -> Vec<[[f32; 3]; 3]> {
        let (a, b, c, d) = (
            [-20.0, 0.0, -20.0],
            [-20.0, 0.0, 20.0],
            [20.0, 0.0, 20.0],
            [20.0, 0.0, -20.0],
        );
        vec![[a, b, c], [a, c, d]]
    }

    fn app() -> App {
        let mut app = App::new();
        install(&mut app, true);
        app
    }

    #[test]
    fn a_late_header_replaces_titanium_build_settings_and_key_but_not_macs() {
        use crate::online::OnlineState;
        use eq_client_assets::{scale::ZoneScale, ui::InstalledClient};
        use eq_client_state::online::testing;
        for client in [InstalledClient::Titanium, InstalledClient::EqMac] {
            let mut app = app();
            let mut online = OnlineState::new(true);
            testing::admit(&mut online, 11, testing::player(7));
            app.insert_resource(online)
                .init_resource::<eq_client_state::ViewerSettings>();
            app.world_mut()
                .resource_mut::<eq_client_state::ViewerSettings>()
                .0
                .installed_client = client;
            app.world_mut().resource_mut::<ZoneNavMesh>().start(
                ("zone", ZoneLayout::default()),
                floor(),
                None,
                None,
                settings(client, ZoneScale::default()),
            );
            let navmesh = app.world().resource::<ZoneNavMesh>();
            let source = navmesh.source.as_ref().unwrap();
            let old_key = cache::key(&source.triangles, source.world.as_ref(), &source.settings);
            let cancelled = Arc::clone(&navmesh.making.as_ref().unwrap().cancel);
            let mut header = [0; 700];
            header[592] = 1;
            testing::news(
                &mut app.world_mut().resource_mut::<OnlineState>(),
                [eq_client_core::WorldEvent::ZoneDescription(
                    eq_client_core::zones::titanium_description(&header).unwrap(),
                )],
            );
            app.update();
            let navmesh = app.world().resource::<ZoneNavMesh>();
            let source = navmesh.source.as_ref().unwrap();
            let new_key = cache::key(&source.triangles, source.world.as_ref(), &source.settings);
            assert_eq!(old_key != new_key, client == InstalledClient::Titanium);
            assert_eq!(
                cancelled.load(Ordering::Relaxed),
                client == InstalledClient::Titanium
            );
            assert_eq!(
                source.settings,
                settings(
                    client,
                    ZoneScale {
                        classic_reduced: true
                    }
                )
            );
        }
    }

    #[test]
    fn the_mesh_is_taken_once_ready_and_dropped_on_leaving() {
        let mut app = app();
        app.world_mut().resource_mut::<ZoneNavMesh>().start(
            ("zone", ZoneLayout::default()),
            floor(),
            None,
            None,
            Settings::sized(walker_sizes()),
        );
        let started = Instant::now();
        while app
            .world()
            .resource::<ZoneNavMesh>()
            .for_walker(6.0)
            .ok()
            .is_none()
        {
            assert!(started.elapsed().as_secs() < 60, "never ready");
            app.update();
        }
        let navmesh = app.world().resource::<ZoneNavMesh>();
        assert!(navmesh.making.is_none());
        assert_eq!(navmesh.for_walker(6.0).ok().unwrap().island_count(), 1);
        // It plans for walkers up to the tallest size, an ogre's 9, and no
        // taller.
        assert!(navmesh.for_walker(3.0).ok().is_some() && navmesh.for_walker(9.0).ok().is_some());
        assert!(navmesh.for_walker(9.5).ok().is_none());
        app.world_mut().resource_mut::<ZoneNavMesh>().leave();
        assert!(
            app.world()
                .resource::<ZoneNavMesh>()
                .for_walker(6.0)
                .ok()
                .is_none()
        );
    }

    #[test]
    fn leaving_stops_the_build() {
        let mut app = app();
        let mut navmesh = app.world_mut().resource_mut::<ZoneNavMesh>();
        navmesh.start(
            ("zone", ZoneLayout::default()),
            floor(),
            None,
            None,
            Settings::sized(walker_sizes()),
        );
        let cancel = Arc::clone(&navmesh.making.as_ref().unwrap().cancel);
        navmesh.leave();
        assert!(cancel.load(Ordering::Relaxed));
        assert!(navmesh.making.is_none() && navmesh.for_walker(6.0).ok().is_none());
        app.update();
        assert!(
            app.world()
                .resource::<ZoneNavMesh>()
                .for_walker(6.0)
                .ok()
                .is_none()
        );
    }

    #[test]
    fn a_walk_without_a_mesh_names_why() {
        let mut off = App::new();
        install(&mut off, false);
        let navmesh = off.world().resource::<ZoneNavMesh>();
        assert_eq!(navmesh.for_walker(6.0).err(), Some(GridReason::Disabled));

        let mut app = app();
        assert_eq!(
            app.world().resource::<ZoneNavMesh>().for_walker(6.0).err(),
            Some(GridReason::Missing)
        );
        app.world_mut().resource_mut::<ZoneNavMesh>().start(
            ("floor", ZoneLayout::default()),
            floor(),
            None,
            None,
            Settings::sized(walker_sizes()),
        );
        assert_eq!(
            app.world().resource::<ZoneNavMesh>().for_walker(6.0).err(),
            Some(GridReason::Building)
        );
        let started = Instant::now();
        while app.world().resource::<ZoneNavMesh>().mesh.is_none() {
            assert!(started.elapsed().as_secs() < 60, "never ready");
            app.update();
        }
        let navmesh = app.world().resource::<ZoneNavMesh>();
        assert!(navmesh.for_walker(6.0).is_ok());
        assert_eq!(navmesh.for_walker(9.5).err(), Some(GridReason::TooTall));
    }
}
