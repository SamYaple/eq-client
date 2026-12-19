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
pub mod asset_loads;
pub mod body_model;
pub mod breath;
pub mod doors;
pub mod drawn;
pub mod gpu_assets;
pub mod online;
pub mod picking;
pub mod rich_light;
pub mod scene;
pub mod scene_collision;
pub mod underwater;
pub mod weather;
pub mod zone;
pub mod zone_navmesh;
