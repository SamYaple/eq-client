//! `--bench`: a frame-time measurement of one fixed offline scene, for the
//! nightly performance run. Once the scene is ready the viewer waits out a
//! warm-up, then turns the camera one whole turn round the character at an
//! even pace while it records every frame's time, writes the figures as
//! JSON and ends the client.
//!
//! The run draws as fast as it can: no frame cap and no vsync, and it keeps
//! drawing at full pace without the window's focus, so the figures measure
//! the client's own work rather than the monitor or the desktop.

use bevy::prelude::*;
use std::path::PathBuf;
use std::time::Duration;

/// A frame slower than this is a hitch: below 30 a second.
const HITCH: Duration = Duration::from_micros(33_334);
/// How long the scene may take to become ready before the run gives up.
const READY_LIMIT: Duration = Duration::from_secs(180);

/// What a bench run measures and where it writes the result.
#[derive(Clone, Debug, PartialEq)]
pub struct BenchConfig {
    /// The JSON file the figures are written to.
    pub output: PathBuf,
    /// Seconds to wait after the scene is ready before measuring, so
    /// textures and first-use pipelines are in place.
    pub warmup: Duration,
    /// Seconds to measure; the camera makes one whole turn in this time.
    pub measure: Duration,
}

/// Where the run is.
#[derive(Resource)]
struct Bench {
    config: BenchConfig,
    /// Real time since the app began, when the run gave up waiting.
    deadline: Duration,
    phase: Phase,
}

enum Phase {
    /// The scene is not ready yet.
    Waiting,
    /// Ready since this real time; measuring starts after the warm-up.
    WarmingUp { ready: Duration },
    /// Measuring since this real time, from this camera yaw.
    Measuring {
        started: Duration,
        yaw: f32,
        frames: Vec<Duration>,
    },
    /// The figures are written; the client is ending.
    Done,
}

/// The frame-time figures a run writes.
#[derive(Debug, PartialEq)]
pub(crate) struct Figures {
    pub(crate) frames: usize,
    pub(crate) seconds: f64,
    pub(crate) mean_ms: f64,
    pub(crate) p50_ms: f64,
    pub(crate) p95_ms: f64,
    pub(crate) p99_ms: f64,
    pub(crate) max_ms: f64,
    pub(crate) hitches: usize,
}

impl Figures {
    /// The figures for these frame times; None for no frames.
    pub(crate) fn of(frames: &[Duration]) -> Option<Self> {
        if frames.is_empty() {
            return None;
        }
        let mut sorted = frames.to_vec();
        sorted.sort_unstable();
        let total: Duration = sorted.iter().sum();
        let ms = |duration: Duration| duration.as_secs_f64() * 1000.0;
        // Nearest rank: the smallest time at least this many percent of
        // frames take no longer than.
        let rank = |percent: usize| {
            let index = (percent * sorted.len())
                .div_ceil(100)
                .clamp(1, sorted.len());
            ms(sorted[index - 1])
        };
        let count = f64::from(u32::try_from(sorted.len()).unwrap_or(u32::MAX));
        Some(Self {
            frames: sorted.len(),
            seconds: total.as_secs_f64(),
            mean_ms: ms(total) / count,
            p50_ms: rank(50),
            p95_ms: rank(95),
            p99_ms: rank(99),
            max_ms: ms(sorted[sorted.len() - 1]),
            hitches: sorted.iter().filter(|frame| **frame > HITCH).count(),
        })
    }

    fn json(&self, zone: &str, build: Option<&str>, size: (u32, u32)) -> serde_json::Value {
        serde_json::json!({
            "zone": zone,
            "build": build,
            "width": size.0,
            "height": size.1,
            "frames": self.frames,
            "seconds": self.seconds,
            "fps": if self.seconds > 0.0 {
                f64::from(u32::try_from(self.frames).unwrap_or(u32::MAX)) / self.seconds
            } else {
                0.0
            },
            "mean_ms": self.mean_ms,
            "p50_ms": self.p50_ms,
            "p95_ms": self.p95_ms,
            "p99_ms": self.p99_ms,
            "max_ms": self.max_ms,
            "hitches": self.hitches,
        })
    }
}

/// Sets the window and update pace a bench run needs, and its systems.
pub(crate) fn install(app: &mut App, config: BenchConfig, window: &mut Window) {
    window.present_mode = bevy::window::PresentMode::AutoNoVsync;
    app.insert_resource(bevy::winit::WinitSettings::continuous())
        .insert_resource(Bench {
            config,
            deadline: READY_LIMIT,
            phase: Phase::Waiting,
        })
        .add_systems(Update, turn_camera)
        .add_systems(Last, step);
}

/// Advances the run each frame: waits for the scene, warms up, records
/// the frame's time, and writes the figures at the end.
fn step(
    time: Res<Time<Real>>,
    mut bench: ResMut<Bench>,
    (online, front, loading): (
        Res<crate::online::OnlineState>,
        Res<crate::login::FrontEnd>,
        Option<Res<crate::loading::Loading>>,
    ),
    (settings, scene): (Res<super::ViewerSettings>, Res<super::SceneInfo>),
    cameras: Query<&crate::camera::OrbitCamera>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut exit: MessageWriter<AppExit>,
) {
    let now = time.elapsed();
    let covered = loading.is_some_and(|loading| loading.covered());
    let ready = super::screenshot_ready(&front, &online, covered);
    let Bench {
        config,
        deadline,
        phase,
    } = &mut *bench;
    match phase {
        Phase::Waiting if ready => *phase = Phase::WarmingUp { ready: now },
        Phase::Waiting if now >= *deadline => {
            error!("Bench: the scene was not ready in time");
            *phase = Phase::Done;
            exit.write(AppExit::error());
        }
        Phase::WarmingUp { ready } if now.saturating_sub(*ready) >= config.warmup => {
            info!("Bench: measuring for {:?}", config.measure);
            *phase = Phase::Measuring {
                started: now,
                yaw: cameras.iter().next().map_or(0.0, |camera| camera.yaw),
                frames: Vec::new(),
            };
        }
        Phase::Measuring {
            started, frames, ..
        } => {
            frames.push(time.delta());
            if now.saturating_sub(*started) < config.measure {
                return;
            }
            let size = windows.single().map_or((0, 0), |window| {
                (window.physical_width(), window.physical_height())
            });
            let written = Figures::of(frames)
                .map(|figures| figures.json(&scene.zone_name, settings.0.build_identity, size))
                .ok_or_else(|| "no frames were drawn".to_owned())
                .and_then(|value| {
                    serde_json::to_string_pretty(&value).map_err(|error| error.to_string())
                })
                .and_then(|text| {
                    std::fs::write(&config.output, text).map_err(|error| error.to_string())
                });
            *phase = Phase::Done;
            match written {
                Ok(()) => {
                    info!("Bench: figures written to {}", config.output.display());
                    exit.write(AppExit::Success);
                }
                Err(error) => {
                    error!("Bench: the figures could not be written: {error}");
                    exit.write(AppExit::error());
                }
            }
        }
        _ => {}
    }
}

/// While measuring, turns the camera one whole turn round the character at
/// an even pace over the measured time, so every run sees the same views.
fn turn_camera(
    time: Res<Time<Real>>,
    bench: Res<Bench>,
    mut cameras: Query<&mut crate::camera::OrbitCamera>,
) {
    let Phase::Measuring { started, yaw, .. } = bench.phase else {
        return;
    };
    let measure = bench.config.measure.as_secs_f32().max(f32::EPSILON);
    let turned = (time.elapsed().saturating_sub(started).as_secs_f32() / measure).min(1.0);
    for mut camera in &mut cameras {
        camera.yaw = yaw + std::f32::consts::TAU * turned;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(values: &[u64]) -> Vec<Duration> {
        values.iter().copied().map(Duration::from_millis).collect()
    }

    #[test]
    fn no_frames_have_no_figures() {
        assert_eq!(Figures::of(&[]), None);
    }

    #[test]
    fn figures_use_nearest_rank_percentiles_and_count_hitches() {
        // 100 frames: 1..=100 ms.
        let frames: Vec<Duration> = (1..=100).map(Duration::from_millis).collect();
        let figures = Figures::of(&frames).expect("frames");
        assert_eq!(figures.frames, 100);
        assert!((figures.mean_ms - 50.5).abs() < 1e-9);
        assert!((figures.p50_ms - 50.0).abs() < 1e-9);
        assert!((figures.p95_ms - 95.0).abs() < 1e-9);
        assert!((figures.p99_ms - 99.0).abs() < 1e-9);
        assert!((figures.max_ms - 100.0).abs() < 1e-9);
        // 34 ms and slower are hitches: 67 frames.
        assert_eq!(figures.hitches, 67);
    }

    #[test]
    fn one_frame_is_every_percentile() {
        let figures = Figures::of(&ms(&[7])).expect("a frame");
        assert!((figures.p50_ms - 7.0).abs() < 1e-9);
        assert!((figures.p99_ms - 7.0).abs() < 1e-9);
        assert_eq!(figures.hitches, 0);
    }

    #[test]
    fn json_carries_the_scene_and_the_rate() {
        let figures = Figures::of(&ms(&[10, 10, 10, 10])).expect("frames");
        let value = figures.json("qeynos2", Some("abc"), (1920, 1080));
        assert_eq!(value["zone"], "qeynos2");
        assert_eq!(value["width"], 1920);
        assert_eq!(value["frames"], 4);
        let fps = value["fps"].as_f64().expect("fps");
        assert!((fps - 100.0).abs() < 1e-6);
    }
}
