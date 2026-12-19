//! A drawn spawn the server reports.
use bevy::prelude::Component;

/// A drawn spawn the server reports, and how it is carried between reports.
#[derive(Component)]
pub struct RemoteEntity {
    /// Its spawn ID.
    pub id: u16,
    /// When the server report this entity moves on from came, once placed.
    pub seen: Option<std::time::Instant>,
    /// Where its soles were drawn the frame before, since that report, and
    /// how it falls ([`eq_client_core::carried_soles`]).
    pub soles: Option<eq_client_core::DrawnSoles>,
    /// This report started ordinary gravity from explicit rest. A later
    /// fly-mode appearance change can stop that fall without a new position.
    pub rest_report: bool,
    /// What is left of the latest report's correction to the drawn model.
    pub correction: eq_client_core::Correction,
    /// How far under the reported position a drawn model's soles hang, in
    /// world units; None for a marker, which stays where the server says.
    pub feet: Option<f32>,
    /// The size its model is drawn by ([`crate::drawn::Drawn::size`]), which sets how far
    /// its soles reach for the floor.
    pub size: f32,
    /// Where the client generation has carried it since that report, frame
    /// by frame, as its program steps a spawn
    /// ([`eq_client_core::movement::carry`]).
    pub carried: Option<eq_client_core::movement::Carried>,
    /// The boat it rides, linked at its latest report, with the boat's pose
    /// then and as last drawn: `carried` is then in that boat's frame
    /// (the renderer's `ride`).
    pub ride: Option<(
        eq_client_core::movement::CarrierSample,
        eq_client_core::WorldPosition,
        eq_client_core::WorldPosition,
    )>,
}

impl RemoteEntity {
    /// A spawn not yet placed, whose model's soles hang `feet` under its
    /// reported position (None for a marker), drawn by `size`.
    #[must_use]
    pub const fn new(id: u16, feet: Option<f32>, size: f32) -> Self {
        Self {
            id,
            seen: None,
            soles: None,
            rest_report: false,
            correction: eq_client_core::Correction::NONE,
            feet,
            size,
            carried: None,
            ride: None,
        }
    }
}

impl RemoteEntity {
    /// How far under the reported position its model's soles hang, in
    /// world units; None for a marker.
    #[must_use]
    pub const fn feet(&self) -> Option<f32> {
        self.feet
    }

    /// Its vertical speed as this client carries it between reports, in
    /// units a 50 ms step, upward positive: the report's speed less the
    /// gravity taken off since, 0 once it stands on a floor. None until
    /// its soles are carried from a floor ([`eq_client_core::DrawnSoles`]).
    #[must_use]
    pub fn carried_vertical(&self) -> Option<f32> {
        self.soles.and_then(|soles| soles.fall)
    }

    /// Live motion relative to its carrier, only for the current report.
    #[must_use]
    pub fn carried_velocity(&self, reported: std::time::Instant) -> Option<[f32; 3]> {
        self.carried
            .as_ref()
            .filter(|_| self.seen == Some(reported))
            .map(|carried| carried.velocity)
    }
}
