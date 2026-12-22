//! The spawns drawn near the player: which are drawn, the models read for
//! them, and a drawn spawn the server reports.
use bevy::prelude::*;
use eq_client_assets::characters::CharacterArchives;
use eq_client_core::player_models::{Generation, LuclinModels};
use eq_client_core::world::Spawn;
use std::collections::{BTreeMap, BTreeSet};

/// A model by code and look.
pub type ModelKey = (&'static str, Generation);

/// How many models are read side by side. The pool they are read on has four
/// threads on most machines; this leaves one to the zone's scene, and then to
/// route searches.
pub const MODELS_AT_ONCE: usize = 3;

/// The spawns drawn near the player and the models read for them.
#[derive(Resource, Default)]
pub struct NearbyEntities {
    /// Each drawn spawn's root, by spawn ID.
    pub rendered: BTreeMap<u16, Entity>,
    /// What each drawn spawn looked like when its model was placed.
    pub revisions: BTreeMap<u16, DrawnSpawn>,
    /// Which ordinary roots were prepared for a canonical carrier report.
    pub carrier_roots: BTreeSet<u16>,
    /// Texture selection shared by loaded models and outstanding reads.
    pub graphics_packs: Vec<String>,
    /// Each model read for this zone, by code and look; None where neither
    /// look could be read.
    pub models: BTreeMap<ModelKey, Option<crate::character::PreparedCharacter>>,
    /// The models being read in the background, and those waiting to be.
    pub loading: crate::asset_loads::Loads<ModelKey, Loaded, MODELS_AT_ONCE>,
    /// The Luclin models the viewer chose, as they were when this zone's
    /// first spawn was drawn: a change in the client shows from the next
    /// zone, and the options file is read at each entry into the world. The
    /// program reads its keys once, at start-up (R49-44 b): labelled
    /// departure `model-keys-each-zone`.
    pub luclin: Option<LuclinModels>,
    /// The Luclin models found missing this run, each said once.
    pub luclin_missing: BTreeSet<&'static str>,
    /// The archives this zone's models are read from, each parsed once and
    /// held until every spawn chosen is drawn.
    pub archives: CharacterArchives,
    /// Seconds since the last spawn was drawn out in the open.
    pub elapsed: f32,
    /// Whether the last pass drew every spawn it chose, so none is still to
    /// pop in.
    pub settled: bool,
    /// The zone header's classic model scale flag the drawn spawns were
    /// scaled by.
    pub scaled_by: Option<u32>,
    /// How many spawns the last pass chose to load.
    pub chosen: usize,
}

impl NearbyEntities {
    /// Select the texture sources before polling the current model load.
    pub fn select_graphics(&mut self, commands: &mut Commands, packs: &[String]) {
        if packs != self.graphics_packs {
            self.clear_models(commands);
            packs.clone_into(&mut self.graphics_packs);
        }
    }

    /// Forgets the spawns drawn for an admission the world forgot, and the
    /// models loaded for its zone.
    pub fn forget(&mut self, commands: &mut Commands) {
        self.luclin = None;
        // The next zone's player is drawn before that zone's header comes, so
        // the header must scale them again even if it repeats this one's.
        self.scaled_by = None;
        // The selection belongs to the viewer, the readers to the old zone.
        self.clear_models(commands);
    }

    fn clear_models(&mut self, commands: &mut Commands) {
        for (_, entity) in std::mem::take(&mut self.rendered) {
            commands.entity(entity).despawn();
        }
        self.models.clear();
        self.archives = CharacterArchives::default();
        self.loading.clear();
        self.revisions.clear();
        self.carrier_roots.clear();
        self.settled = false;
    }

    /// Whether every spawn near the player is drawn, as of the last pass.
    #[must_use]
    pub const fn settled(&self) -> bool {
        self.settled
    }

    /// Says whether the last pass drew every spawn it chose.
    #[cfg(any(test, feature = "testing"))]
    pub const fn set_settled(&mut self, settled: bool) {
        self.settled = settled;
    }
}

/// A model read and prepared in the background, and why its Luclin look
/// could not be read where that was the one asked for.
pub struct Loaded {
    /// The model, where either look could be read.
    pub model: Option<crate::character::PreparedCharacter>,
    /// The assets it is drawn with, to store before it is drawn.
    pub staged: crate::staged::Staged,
    /// The Luclin model that could not be read, where one was asked for.
    pub luclin_missing: Option<String>,
}

/// What a drawn spawn's model was placed for: its revision, race, gender
/// and size.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DrawnSpawn(u64, u32, u32, u32);

impl DrawnSpawn {
    /// The spawn as it is now.
    #[must_use]
    pub fn of(spawn: &Spawn) -> Self {
        let s = &spawn.state;
        Self(spawn.revision, s.race, s.gender, s.size.to_bits())
    }
}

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
