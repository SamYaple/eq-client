use super::{GeometryError, MeshData, Sample, sweep};
use eq_client_assets::path_style::Style;

/// Monotonic texture cycling over successfully loaded frames only.
/// It has no route lifetime, request timeout or authoritative outcome.
#[derive(Clone, Debug, Default)]
pub struct FrameClock {
    index: usize,
    last_millis: u64,
}

impl FrameClock {
    /// Starts/restarts at the first available image at this monotonic time.
    pub fn start(now_millis: u64) -> Self {
        Self {
            index: 0,
            last_millis: now_millis,
        }
    }

    /// Selects from the caller's ready-frame vector. Advance once only when
    /// elapsed is strictly greater than the interval, with no catch-up burst.
    /// Equality waits. Zero ready frames means no image, not a fallback.
    ///
    /// Rebuild/start the clock when that vector/style changes, so a newly
    /// loaded frame cannot accidentally inherit an unrelated animation epoch.
    pub fn poll(
        &mut self,
        now_millis: u64,
        interval_millis: u32,
        loaded_count: usize,
    ) -> Option<usize> {
        if loaded_count == 0 {
            return None;
        }
        if now_millis < self.last_millis {
            *self = Self::start(now_millis);
        }
        if now_millis - self.last_millis > u64::from(interval_millis) {
            self.index = (self.index % loaded_count + 1) % loaded_count;
            self.last_millis = now_millis;
        }
        self.index %= loaded_count;
        Some(self.index)
    }
}

/// Presentation-only custody of explicitly unattributed received geometry.
///
/// Admission stamps reject old-session work. They do not correlate geometry
/// with a selected member, acknowledge a request or disambiguate two requests
/// in one admission. Only intentional new requests reopen acceptance after End
/// Find. The local `/find` planner owns entirely separate state.
#[derive(Clone, Debug, Default)]
pub struct ReceivedPath {
    admission: Option<u64>,
    accepting: bool,
    mesh: Option<MeshData>,
    clock: FrameClock,
}

impl ReceivedPath {
    /// Clears all presentation state on admission replacement or departure.
    pub fn enter(&mut self, admission: Option<u64>) {
        if self.admission != admission {
            *self = Self {
                admission,
                ..Self::default()
            };
        }
    }

    /// Marks an intentional request in the current confirmed admission.
    /// This clears prior draw data and restarts presentation, without sending
    /// anything or claiming that the server accepted the request.
    pub fn request(&mut self, admission: u64, now_millis: u64) -> bool {
        if self.admission != Some(admission) {
            return false;
        }
        self.mesh = None;
        self.clock = FrameClock::start(now_millis);
        self.accepting = true;
        true
    }

    /// Clears the local path and ignores later geometry until a new intentional
    /// request. There is no cancel packet or synthesized server response.
    pub fn end(&mut self) {
        self.accepting = false;
        self.mesh = None;
        self.clock = FrameClock::default();
    }

    /// Accepts prepared graphics samples only within the active admission and
    /// acceptance window. Invalid replacement data clears the old draw rather
    /// than leaving it looking like a successfully updated route.
    ///
    /// # Errors
    /// Returns the CPU sweep error for an eligible but unusable replacement.
    /// Ineligible/late input returns `Ok(false)` and changes nothing.
    pub fn receive(
        &mut self,
        admission: u64,
        style: &Style,
        samples: &[Sample],
        now_millis: u64,
    ) -> Result<bool, GeometryError> {
        if self.admission != Some(admission) || !self.accepting {
            return Ok(false);
        }
        self.mesh = None;
        self.clock = FrameClock::start(now_millis);
        self.mesh = Some(sweep(style, samples)?);
        Ok(true)
    }

    /// Currently accepted CPU mesh, without target/member or ACK metadata.
    /// Image readiness must still gate actual drawing in the future adapter.
    pub fn mesh(&self) -> Option<&MeshData> {
        self.mesh.as_ref()
    }

    /// The ready-frame index for this path, or none without geometry/images.
    pub fn frame(
        &mut self,
        now_millis: u64,
        interval_millis: u32,
        loaded_count: usize,
    ) -> Option<usize> {
        self.mesh.as_ref()?;
        self.clock.poll(now_millis, interval_millis, loaded_count)
    }
}

#[cfg(test)]
mod tests;
