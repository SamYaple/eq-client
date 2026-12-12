//! Calibrated P99 input; no movement is generated without a session grant.
//!
//! The decision lives in the engine-free `eq-client-movement` crate. This
//! module holds the engine's side of it ([`engine`]) and the tests that run
//! the decision through the engine. The tests of a helper that need the
//! engine sit in a module of the helper's name here, beside its names.
#[cfg(test)]
mod belongings_tests;
#[cfg(test)]
mod boat_pace_tests;
pub(crate) mod body_model;
#[cfg(test)]
mod carrier_floor_tests;
#[cfg(test)]
mod carrier_walls;
#[cfg(test)]
mod chase_turn_tests;
mod engine;
#[cfg(test)]
mod ground_tests;
#[cfg(test)]
mod key_turn_tests;
#[cfg(test)]
mod latency_tests;
#[cfg(test)]
mod release_animation_tests;
#[cfg(test)]
mod release_tests;
#[cfg(test)]
mod rider_animation_tests;
#[cfg(test)]
mod surface_cost_tests;
#[cfg(test)]
mod surface_tail_tests;
#[cfg(test)]
mod surface_tests;
#[cfg(test)]
mod teleport_camera_tests;
#[cfg(test)]
mod turn_tests;

/// The boat helper's names, and its tests that need the engine.
pub(crate) mod boats {
    pub(crate) use eq_client_movement::boats::*;

    #[cfg(test)]
    use bevy::prelude::*;
    #[cfg(test)]
    use eq_client_core::movement::Carriers;
    #[cfg(test)]
    use eq_client_core::{WorldPosition, movement::CollisionWorld};
    #[cfg(test)]
    use std::time::Instant;

    #[cfg(test)]
    mod tests;
}

/// The follow helper's names, and its tests that need the engine.
#[cfg(test)]
mod follow {
    use bevy::prelude::*;
    use eq_client_core::{SpawnKind, WorldPosition};
    pub(super) use eq_client_movement::follow::*;

    mod tests;
}

/// The headroom helper's names, and its tests that need the engine.
#[cfg(test)]
mod headroom {
    pub(super) use eq_client_movement::headroom::*;

    #[allow(
        clippy::float_cmp,
        reason = "strict room and exact rollback boundaries"
    )]
    mod tests;
}

/// The melee positioning helper's names, and its tests that need the engine.
pub(crate) mod melee {
    pub(crate) use eq_client_movement::melee::*;

    #[cfg(test)]
    use bevy::prelude::*;
    #[cfg(test)]
    use eq_client_core::{SpawnKind, WorldPosition, abilities};
    #[cfg(test)]
    use std::time::{Duration, Instant};

    #[cfg(test)]
    mod tests;
}

/// The pose helper's names, and its tests that need the engine.
pub(crate) mod pose {
    pub(crate) use eq_client_movement::pose::*;

    #[cfg(test)]
    use bevy::prelude::*;

    #[cfg(test)]
    mod tests;
}

/// The shoreline helper's names, and its tests that need the engine.
#[cfg(test)]
mod shoreline {
    use bevy::prelude::Vec3;
    use eq_client_core::{
        MovementMode,
        movement::{
            CollisionWorld, SHORELINE_COOLDOWN, SHORELINE_FRAMES, ShorelineFrame, SwimDepth,
        },
    };
    pub(super) use eq_client_movement::shoreline::*;
    use std::time::{Duration, Instant};

    mod tests;
}

#[cfg(test)]
use super::keys::KeyMap;
#[cfg(test)]
use super::{
    Collision, OrbitCamera, Player,
    camera::{MouseAim, MouseLook},
    online,
};
#[cfg(test)]
use bevy::prelude::*;
#[cfg(test)]
use engine::transform_of;
pub(crate) use engine::{
    Liquid, drawn_of, input, interpolate, spend_endurance, stop_autorun_after_failed_script,
};
#[cfg(test)]
use eq_client_assets::{falls::FallCost, regions::ZoneLine, ui::InstalledClient};
#[cfg(test)]
use eq_client_core::PostureCommand;
#[cfg(test)]
use eq_client_core::ZoningCommand;
#[cfg(test)]
use eq_client_core::hazards::HazardCommand;
#[cfg(test)]
use eq_client_core::movement::MotionCommand;
#[cfg(test)]
use eq_client_core::movement::keys::{ActSet, Keyboard};
#[cfg(test)]
use eq_client_core::{
    ClientCommand, DiagonalAlong, DiagonalRates, GroundedDiagonal, HeadingUpdate, JumpPosture,
    MovementMode, MovementRequest, Pace, Posture, StepCommand, StrafeSide, Support,
    hazards::Hazard,
    movement::{
        AirborneController, CollisionWorld, Landing, PROVISIONAL_PHYSICS, VerticalPhysics, frame,
        frame::{SentYaw, arc},
        swim_speed,
    },
    qol::{Fix, Settings},
    stamp::Stamp,
    world::ClientWorld,
    world_position,
};
pub(crate) use eq_client_movement::*;
// The engine's prelude has a `Pointer` of its own.
pub(crate) use eq_client_movement::Pointer;
#[cfg(test)]
use std::time::{Duration, Instant};

#[cfg(test)]
pub(super) mod tests;
