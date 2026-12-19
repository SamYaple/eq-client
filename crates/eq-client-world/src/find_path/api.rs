use bevy::prelude::*;
use eq_client_assets::ui::InstalledClient;
use std::path::PathBuf;

/// Module-owned presentation set in the existing presentation stage. Producers
/// may order their snapshot/message work before it; there is no network sender.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PresentationSet;

/// Optional explicit installation. Without it the presentation may use the
/// ordinary viewer settings; an unknown/unsupported generation draws nothing.
#[derive(Resource, Clone, Debug, Default)]
pub struct Config {
    /// User-owned installation directory, never a bundled asset directory.
    pub directory: Option<PathBuf>,
    /// Confirmed installed generation that owns the style format.
    pub client: Option<InstalledClient>,
}

/// Current visual-model inputs supplied by the normal scene owner.
/// No body-size estimate or GM authority is inferred in the graphics consumer.
#[derive(Resource, Clone, Debug, Default)]
pub struct PlayerSnapshot {
    /// Admission that supplied these inputs; unavailable at scene departure.
    pub admission: Option<u64>,
    /// Measured soles in raw `(world Y, world X, up)` coordinates.
    pub feet_raw: Option<[f32; 3]>,
    /// Current model `ROffset` already multiplied by its actual draw scale.
    pub scaled_roffset: Option<f32>,
    /// Confirmed ordinary native floor-bypass flag, or unknown. The producer
    /// owns identity/current-spawn checks; the consumer does not infer a role.
    pub skip_floor: Option<bool>,
}

/// Ordered local graphics actions. Geometry carries no request token, member
/// identity, acknowledgment or transport outcome. All raw points stay in their
/// received native `(world Y, world X, up)` frame until presentation converts.
#[derive(Message, Clone, Debug)]
pub enum Action {
    /// Admission replacement/departure clears old route and draw ownership.
    Admission(Option<u64>),
    /// A deliberate new request reopens geometry acceptance, even after End.
    Request {
        /// Confirmed current admission.
        admission: u64,
    },
    /// Untagged geometry for this admission. `points` excludes the separate
    /// destination and retains original received order; traversal reverses once.
    Geometry {
        /// Admission stamped by the producer, not an invented wire field.
        admission: u64,
        /// Separate received destination used for local `FinishRange` only.
        destination: [f32; 3],
        /// Remaining received rows, before the native reverse traversal.
        points: Vec<[f32; 3]>,
    },
    /// Clears active/waiting/draw state without closing current acceptance.
    NoPath {
        /// Current admission.
        admission: u64,
    },
    /// Explicit local End, including while waiting or without ready images.
    /// Clears visuals and suppresses late geometry until a deliberate Request.
    End {
        /// Current admission.
        admission: u64,
    },
}

/// Read-only, admission-scoped local presentation status for UI coordination.
/// Drawable means a visible-enabled render entity, not measured screen pixels.
/// Nothing here establishes server success or a selected-member association.
#[derive(Resource, Clone, Debug, Default)]
pub struct Status {
    /// The admission the status belongs to, once there is one.
    pub admission: Option<u64>,
    /// Where the presentation is.
    pub phase: Phase,
    /// Whether a path is drawn and visible.
    pub drawable: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Idle,
    Waiting,
    Active,
    Ended,
}

impl Status {
    /// Whether End can cancel a pending intentional request or accepted route,
    /// including routes whose textures, model inputs or mesh are unavailable.
    pub fn can_end(&self, admission: u64) -> bool {
        self.admission == Some(admission) && matches!(self.phase, Phase::Waiting | Phase::Active)
    }

    /// Whether this admission has accepted geometry, independent of textures.
    pub fn active(&self, admission: u64) -> bool {
        self.admission == Some(admission) && self.phase == Phase::Active
    }

    /// Whether its current mesh/material entity is enabled for drawing.
    pub fn drawable(&self, admission: u64) -> bool {
        self.admission == Some(admission) && self.drawable
    }

    /// Explicit local End or measured local arrival; never server completion.
    pub fn locally_ended(&self, admission: u64) -> bool {
        self.admission == Some(admission) && self.phase == Phase::Ended
    }
}
