//! What a list of measured times comes to: the figures the bench run and the
//! other measurements report.
use std::time::Duration;

/// A frame slower than this is a hitch: below 30 a second.
const HITCH: Duration = Duration::from_micros(33_334);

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

    /// The figures as JSON, with the scene they were measured in.
    pub(crate) fn json(
        &self,
        zone: &str,
        build: Option<&str>,
        size: (u32, u32),
    ) -> serde_json::Value {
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
