//! The 3D world of the client: the zone scene, its collision and navigation
//! mesh, and the models drawn in it.
//!
//! What sits here builds and keeps what is drawn in the world and what
//! walkers and falls meet in it. It reads the session-wide state
//! (`eq-client-state`) and never a window, a skin or the HUD: the renderer
//! builds on this crate, and this crate depends on none of its features.
#![allow(
    clippy::needless_pass_by_value,
    reason = "Bevy systems take their parameters by value; one crate-wide allowance replaces one per system"
)]
pub mod body_model;
pub mod breath;
pub mod drawn;
pub mod online;
pub mod scene_collision;
pub mod weather;
pub mod zone;
pub mod zone_navmesh;
