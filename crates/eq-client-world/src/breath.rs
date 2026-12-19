//! What the player's head breathes in: the head basis of the drawn model,
//! and why a frame could not tell.
pub mod head;

/// Why the current frame could not supply an air observation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Unavailable {
    /// No admitted character.
    OutsideAdmission,
    /// The Gills for Days option skips the air counter.
    Gills,
    /// The admitted character is not in the world now.
    OutOfWorld,
    /// A move waits for the server.
    MovementPending,
    /// The server has not confirmed a move.
    MovementUnconfirmed,
    /// The zone scene is still loading.
    SceneLoading,
    /// No head basis for the drawn model.
    MissingHeadBasis,
    /// The drawn model changed since the basis was read.
    ModelChanged,
    /// The basis belongs to another model.
    ModelMismatch,
    /// The zone header has not said its model scale.
    MissingZoneScale,
    /// The head offset is not a usable number.
    InvalidHeadOffset,
    /// Whether the head is in air or water is unknown.
    UnresolvedMedium,
    /// The server sent no Titanium environment profile for the player.
    MissingProfile,
    /// Alternate advancement effects on air cannot be read.
    AlternateAdvancement,
    /// The equipped modifiers cannot be read.
    Equipment,
    /// The food environment cannot be read.
    Food,
    /// The buff slots are unknown.
    BuffSlots,
    /// A buff's effects on air cannot be read.
    Effects,
    /// An air modifier has no settled buff slot.
    UnslottedModifier,
    /// No breath capacity for these inputs.
    Capacity,
}

impl Unavailable {
    /// A short name for the gap log.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::OutsideAdmission => "outside admission",
            Self::Gills => "gills",
            Self::OutOfWorld => "out of world",
            Self::MovementPending => "movement pending",
            Self::MovementUnconfirmed => "movement unconfirmed",
            Self::SceneLoading => "scene loading",
            Self::MissingHeadBasis => "missing head basis",
            Self::ModelChanged => "model changed",
            Self::ModelMismatch => "model mismatch",
            Self::MissingZoneScale => "missing zone scale",
            Self::InvalidHeadOffset => "invalid head offset",
            Self::UnresolvedMedium => "unresolved medium",
            Self::MissingProfile => "missing profile",
            Self::AlternateAdvancement => "alternate advancement",
            Self::Equipment => "equipment",
            Self::Food => "food",
            Self::BuffSlots => "buff slots",
            Self::Effects => "effects",
            Self::UnslottedModifier => "unslotted modifier",
            Self::Capacity => "capacity",
        }
    }
}
