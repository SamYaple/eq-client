//! Session-wide state the client's Bevy crates share.
//!
//! What sits here is read by more than one part of the client: the sets every
//! frame's systems run in, the launch settings, the real clock and the rules
//! that differ by generation. Nothing here names a window, a skin or the
//! scene: the renderer and the crates between it and this one build on it,
//! and this crate depends on none of them.
#![allow(
    clippy::needless_pass_by_value,
    reason = "Bevy systems take their parameters by value; one crate-wide allowance replaces one per system"
)]
pub mod asks;
pub mod background;
pub mod book_holds;
pub mod character_delete;
pub mod character_select;
pub mod config;
pub mod event_log;
pub mod generations;
pub mod messages;
pub mod online;
pub mod options;
pub mod outbox;
pub mod profile_files;
pub mod real_clock;
pub mod said;
pub mod spell_names;
pub(crate) mod spell_provider;
pub mod stages;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod told;

pub use config::{
    BenchConfig, PackedCompiler, ProjectionStyle, ValidationAction, ViewerConfig, ViewerSettings,
};
pub use messages::Messages;
pub use real_clock::RealClock;
pub use said::Said;
pub use spell_provider::SightProvider;
pub use stages::{InputPhase, Slot, Stage};
