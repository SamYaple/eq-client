//! Received Find Person geometry and explicitly registered presentation,
//! independent of the local `/find` planner, request dispatch and UI ownership.
//!
//! [`register`] installs only the module's presentation systems. The producer
//! supplies admission-stamped geometry and current real model inputs; no network
//! sender or normal app registration is added here. The low-level [`sweep`]
//! remains usable with independently prepared samples. Optional emitter/sound,
//! exact native door filters and backend/clock-origin parity remain bounded.
//! A drawable mesh is not an acknowledgment or selected-member association.

mod api;
mod lifecycle;
mod prepare;
mod presentation;
mod sweep;

pub use api::{Action, Config, PlayerSnapshot, PresentationSet, Status};
pub use presentation::register;

pub use lifecycle::{FrameClock, ReceivedPath};
pub use sweep::{GeometryError, MeshData, Sample, sweep};
