//! Rich Lighting's renderer side ([`eq_client_world::rich_light`]): its
//! order among the scene's systems, and the frame meter that reports its cost.
use bevy::prelude::*;
pub(crate) use eq_client_world::rich_light::*;

/// Registers Rich Lighting's material, state and frame meter.
pub(super) fn register(app: &mut App) {
    eq_client_world::rich_light::register(app);
    meter::register(app);
}

mod meter;

#[cfg(test)]
mod balance_probe;
#[cfg(test)]
mod capture;

/// Registers Rich Lighting's systems in their order, between the zone's
/// lighting and the lying characters as the scene is built.
pub(crate) struct RichLightPlugin;

impl Plugin for RichLightPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                gather,
                swap,
                eq_client_world::blended_ground::dress,
                follow_frames,
                lamps,
                grade,
            )
                .chain()
                .after(crate::lighting::update)
                .before(crate::character::lie)
                .in_set(crate::Stage::Scene),
        );
    }
}
