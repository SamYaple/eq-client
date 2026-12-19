//! What marks the scene: the zone shown, its drawn parts and the player.
use bevy::prelude::*;

/// The zone shown.
#[derive(Resource)]
pub struct SceneInfo {
    /// Its short name; empty with no zone shown.
    pub zone_name: String,
}

/// The player's own model root.
#[derive(Component)]
pub struct Player;

/// A drawn part of the zone shown, despawned when it is left.
#[derive(Component)]
pub struct SceneEntity;
