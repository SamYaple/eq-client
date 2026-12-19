//! Day and night's order among the renderer's systems
//! ([`eq_client_world::daylight`]).
use bevy::prelude::*;
pub(crate) use eq_client_world::daylight::*;

/// Registers the sky's and the sun's update, after the selection preview is
/// remembered and before the spell effects load as the world is received.
pub(crate) struct DaylightPlugin;

impl Plugin for DaylightPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            update
                .after(crate::select_preview::remember)
                .before(crate::spell_effects::load)
                .in_set(crate::Stage::Receive),
        );
    }
}
