//! Optional resource counts for long soaks. `EQ_COUNTERS` names a new file;
//! the client then appends one JSON line at an even pace: what lives in the
//! main and render worlds, the asset collections, the GPU objects and memory,
//! and the interval's frame times. Two lines from equal situations hours apart
//! show what was never let go. Process memory and handles are for an outside
//! sampler, which can join its rows to these by `unix_ms`.

use crate::bench::Figures;
use bevy::{
    ecs::component::ComponentId,
    prelude::*,
    render::{
        ExtractSchedule, MainWorld, RenderApp,
        renderer::{RenderDevice, RenderInstance},
    },
    tasks::{IoTaskPool, Task, TaskPool, block_on, poll_once},
};
use serde_json::{Map, Value, json};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Write},
    path::Path,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const PACE: Duration = Duration::from_mins(1);

/// The run's file and the interval being gathered.
#[derive(Resource)]
struct Counters {
    file: Arc<File>,
    pace: Duration,
    /// When the last line was taken, in real time since the app began.
    last: Duration,
    frames: Vec<Duration>,
    writing: Option<Task<io::Result<()>>>,
}

impl Counters {
    fn new(path: &Path, pace: Duration) -> io::Result<Self> {
        Ok(Self {
            file: Arc::new(File::create_new(path)?),
            pace,
            last: Duration::ZERO,
            frames: Vec::new(),
            writing: None,
        })
    }

    /// Adds a frame; the interval's frames when a line is due.
    fn frame(&mut self, now: Duration, delta: Duration) -> Option<Vec<Duration>> {
        self.frames.push(delta);
        if now.saturating_sub(self.last) < self.pace {
            return None;
        }
        self.last = now;
        Some(std::mem::take(&mut self.frames))
    }

    /// Appends the line off the frame. A line is skipped while the one before
    /// it is still being written, so a slow disk queues nothing.
    fn write(&mut self, row: &Value) {
        if let Some(task) = &mut self.writing {
            match block_on(poll_once(task)) {
                None => {
                    warn!("Counters: a line was skipped, the last one is still being written");
                    return;
                }
                Some(Err(error)) => warn!("Counters: a line was not written: {error}"),
                Some(Ok(())) => {}
            }
        }
        let line = format!("{row}\n");
        let file = Arc::clone(&self.file);
        self.writing = Some(
            IoTaskPool::get_or_init(TaskPool::new)
                .spawn(async move { (&*file).write_all(line.as_bytes()) }),
        );
    }
}

/// How many entities a world holds, and how many carry each component. Types
/// that share a printed name are counted together.
fn census(world: &World) -> Value {
    let mut entities = 0_u64;
    let mut held = BTreeMap::<ComponentId, u64>::new();
    for archetype in world.archetypes().iter().filter(|a| !a.is_empty()) {
        let count = u64::from(archetype.len());
        entities += count;
        for id in archetype.iter_components() {
            *held.entry(id).or_default() += count;
        }
    }
    let mut components = BTreeMap::<String, u64>::new();
    for (id, count) in held {
        let name = world
            .components()
            .get_name(id)
            .map_or_else(|| format!("{id:?}"), |name| name.to_string());
        *components.entry(name).or_default() += count;
    }
    json!({
        "entities": entities,
        "archetypes": world.archetypes().len(),
        "components": components,
    })
}

/// How many assets each collection holds. A collection the app never added is
/// null.
fn assets(world: &World) -> Value {
    fn held<A: Asset>(world: &World) -> Value {
        json!(world.get_resource::<Assets<A>>().map(Assets::len))
    }
    json!({
        "audio": held::<AudioSource>(world),
        "font": held::<Font>(world),
        "image": held::<Image>(world),
        "layout": held::<TextureAtlasLayout>(world),
        "mesh": held::<Mesh>(world),
        "midi": held::<crate::zone_audio::MidiMusic>(world),
        "rich_material": held::<eq_client_world::rich_light::RichMaterial>(world),
        "shader": held::<Shader>(world),
        "skin_poses": held::<bevy::mesh::skinning::SkinnedMeshInverseBindposes>(world),
        "spatial_sound": held::<crate::sounds::realism::SpatialSound>(world),
        "standard_material": held::<StandardMaterial>(world),
        "water_material": held::<eq_client_world::water::WaterMaterial>(world),
    })
}

/// The GPU objects the client still holds and the memory behind them; null
/// where the backend gives no report.
fn gpu(world: &World) -> Value {
    let objects = world
        .get_resource::<RenderInstance>()
        .and_then(|instance| instance.generate_report())
        .map(|report| {
            let hub = report.hub_report();
            let kinds = [
                ("bind_groups", &hub.bind_groups),
                ("buffers", &hub.buffers),
                ("compute_pipelines", &hub.compute_pipelines),
                ("render_pipelines", &hub.render_pipelines),
                ("samplers", &hub.samplers),
                ("shader_modules", &hub.shader_modules),
                ("texture_views", &hub.texture_views),
                ("textures", &hub.textures),
            ];
            kinds
                .into_iter()
                .map(|(name, kind)| (name.to_owned(), json!(kind.num_kept_from_user)))
                .collect::<Map<_, _>>()
        });
    let memory = world
        .get_resource::<RenderDevice>()
        .and_then(|device| device.wgpu_device().generate_allocator_report());
    json!({
        "objects": objects,
        "allocations": memory.as_ref().map(|m| m.allocations.len()),
        "allocated_bytes": memory.as_ref().map(|m| m.total_allocated_bytes),
        "reserved_bytes": memory.as_ref().map(|m| m.total_reserved_bytes),
    })
}

fn frame_times(frames: &[Duration]) -> Option<Value> {
    Figures::of(frames).map(|f| {
        json!({
            "count": f.frames, "mean_ms": f.mean_ms, "p50_ms": f.p50_ms, "p95_ms": f.p95_ms,
            "p99_ms": f.p99_ms, "max_ms": f.max_ms, "hitches": f.hitches,
        })
    })
}

/// Notes each frame and, when a line is due, counts both worlds. It runs as
/// the render world extracts, the one point where both are at rest.
fn record(world: &mut World) {
    let Some(time) = world.resource::<MainWorld>().get_resource::<Time<Real>>() else {
        return;
    };
    let (now, delta) = (time.elapsed(), time.delta());
    let Some(frames) = world.resource_mut::<Counters>().frame(now, delta) else {
        return;
    };
    let main = world.resource::<MainWorld>();
    let zone = main
        .get_resource::<crate::SceneInfo>()
        .map(|scene| scene.zone_name.clone());
    let unix_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let row = json!({
        "schema": 1,
        "unix_ms": u64::try_from(unix_ms).unwrap_or(u64::MAX),
        "elapsed_s": now.as_secs(),
        "zone": zone,
        "frames": frame_times(&frames),
        "main": census(main),
        "render": census(world),
        "assets": assets(main),
        "gpu": gpu(world),
    });
    world.resource_mut::<Counters>().write(&row);
}

/// The pace asked for, in whole seconds from 1.
fn pace(value: Option<&str>) -> Option<Duration> {
    value.map_or(Some(PACE), |text| {
        let seconds = text.parse().ok().filter(|seconds| *seconds > 0)?;
        Some(Duration::from_secs(seconds))
    })
}

pub(super) fn install(app: &mut App) {
    let Some(path) = std::env::var_os("EQ_COUNTERS").filter(|path| !path.is_empty()) else {
        return;
    };
    let seconds = std::env::var_os("EQ_COUNTERS_SECONDS");
    let Some(pace) = pace(seconds.as_ref().map(|s| s.to_str().unwrap_or_default())) else {
        warn!("EQ_COUNTERS_SECONDS needs a whole number of seconds from 1");
        return;
    };
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        warn!("EQ_COUNTERS needs the renderer");
        return;
    };
    match Counters::new(Path::new(&path), pace) {
        Ok(counters) => {
            render_app
                .insert_resource(counters)
                .add_systems(ExtractSchedule, record);
        }
        Err(error) => warn!("EQ_COUNTERS needs a new file in an existing directory: {error}"),
    }
}

#[cfg(test)]
mod tests;
