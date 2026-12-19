//! What the rich lighting keeps on the scene's drawn surfaces.
use bevy::prelude::*;

/// A zone surface drawn by its rich material, keeping the plain material it
/// returns to.
#[derive(Component)]
pub struct Parked(pub Handle<StandardMaterial>);
