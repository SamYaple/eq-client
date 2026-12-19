//! Where a name sits over a drawn model.
use bevy::prelude::*;

/// The top of what a model root draws, in the root's own units: where a
/// name over it sits. Whatever draws a root sets it, and an animated model
/// moves it with the head each pose.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Overhead(pub f32);
