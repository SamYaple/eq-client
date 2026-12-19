//! Static zone geometry and region adapters shared by movement and navigation
//! ([`eq_client_world::scene_collision`]).
pub(crate) use eq_client_world::scene_collision::*;

#[cfg(test)]
#[path = "tree_walk_tests.rs"]
mod tree_walk_tests;
