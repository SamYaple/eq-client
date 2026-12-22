//! Explicit current-model inputs; no inferred native state or movement grant.
use eq_client_assets::{
    body::{DefinitionRadius, LiftState, ModelParameters, ScaledBody, SweepSphere},
    regions::RegionKind,
    scale::ZoneScale,
    ui::InstalledClient,
};
use eq_client_core::{
    PostureState,
    movement::{BodySphere, CollisionWorld, HeadroomProbe},
};

/// The admission and exact effective form a selected model was loaded for.
#[derive(Clone, Copy, Debug)]
pub struct Identity {
    /// Existing session owner, not a new authority identifier.
    pub session: u64,
    /// Current authoritative ordinary player class; unknown classes stay `[I]`.
    pub class: u32,
    /// Effective race, gender and requested size before native defaulting.
    pub form: (u32, u32, f32),
}
impl Identity {
    fn same(self, other: Self) -> bool {
        self.session == other.session
            && self.class == other.class
            && self.form.0 == other.form.0
            && self.form.1 == other.form.1
            && self.form.2.to_bits() == other.form.2.to_bits()
    }
}

/// Parameters of one actually selected supported model, bound to its admission.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "bevy", derive(bevy_ecs::component::Component))]
pub struct NativeBody {
    identity: Identity,
    parameters: ModelParameters,
}

/// Independently observed facts at the move's current unlifted origin.
#[derive(Clone, Copy)]
pub struct Observation {
    /// Current admission/effective form. A stale model cannot supply geometry.
    pub identity: Identity,
    /// Actual installed program; unsupported generations remain `[I]`.
    pub client: InstalledClient,
    /// Current received zone scale flag, preserving unavailable versus zero.
    pub zone_scale: Option<u32>,
    /// Native low-byte origin classification, preserving unknown.
    pub region: Option<RegionKind>,
    /// Current authoritative posture; no pending posture is promoted to fact.
    pub posture: Option<PostureState>,
    /// Current zone number, for the existing native no-floor exceptions.
    pub zone: Option<u16>,
}

/// Complete query-only geometry; the existing movement/session gates still apply.
#[derive(Clone, Copy)]
pub struct Query {
    /// World-radius body shape for this posture.
    pub sphere: BodySphere,
    /// Separately dimensioned floor and ceiling probes.
    pub probe: HeadroomProbe,
    /// Required candidate room in this posture.
    pub need: f32,
    /// Standing model reference and width, independent of posture.
    pub scaled: ScaledBody,
    standing_lift: f32,
    ducked: bool,
}
impl Query {
    /// A disposable view; never modifies zone/navigation/carrier source geometry.
    #[must_use]
    pub fn world(self, source: &CollisionWorld) -> CollisionWorld {
        source
            .clone()
            .with_body_sphere(Some(self.sphere))
            .with_body_room(self.probe, self.need, 0.5)
            .with_body_regions(self.standing_lift, self.ducked)
    }
}

/// `world` as a route for this installed program's walker checks its legs.
/// The program raises a walking body by at least its lift's floor, so what
/// stands lower than that never stops it: a lip across a doorway, say. The
/// capsule that checks a leg passes over the same. A program whose body
/// isn't read walks as the capsule, and so do its routes.
#[must_use]
pub fn route_world(client: InstalledClient, world: &CollisionWorld) -> CollisionWorld {
    let world = world.clone();
    if !crate::generations::installed(client).body_sphere {
        return world;
    }
    match client.falls().and_then(|falls| falls.edge_lift) {
        Some(lift) => world.with_low_clearance(lift.floor),
        None => world,
    }
}

/// Why a move walks as the older capsule and not as the program's body
/// sphere. The capsule stands in `[I]` wherever no model adapter is read;
/// each case is named here so that none is a silent fall-through.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Capsule {
    /// The installed program is not Titanium: its body is unread.
    Generation(InstalledClient),
    /// The model was loaded for another admission or form.
    StaleModel,
    /// The zone's scale flag, the origin's region or the posture is not
    /// known yet.
    Unobserved,
    /// The model's parameters give no body at this scale.
    NoDimensions,
    /// The server sent a posture this client has no name for.
    Posture(PostureState),
}

impl NativeBody {
    /// Bind the exact selected definition, successful metadata text and native
    /// key to the model's actual admission/form. Unsupported selections stay `[I]`.
    #[must_use]
    pub fn read(
        definition: Option<DefinitionRadius>,
        text: &str,
        key: &str,
        identity: Identity,
    ) -> Option<Self> {
        let (race, gender, size) = identity.form;
        // eqgame.exe 0x4798d7-0x479905, 0x48c7e7-0x48c88f,
        // 0x48cb1d-0x48cc7c. Other identities/stand-ins are not inferred here.
        if !matches!(race, 1..=12)
            || !matches!(identity.class, 1..=16)
            || gender > 1
            || !size.is_finite()
            || !eq_client_core::races::model(race, gender)?.eq_ignore_ascii_case(key)
        {
            return None;
        }
        Some(Self {
            identity,
            parameters: ModelParameters::read(definition, text, key)?,
        })
    }

    /// Standing dimensions for the successfully selected model's known scale.
    #[must_use]
    pub fn dimensions(self, zone_scale: Option<u32>) -> Option<crate::PlayerBody> {
        let (race, gender, size) = self.identity.form;
        let scaled = self.parameters.titanium_player(
            race,
            gender,
            self.identity.class,
            size,
            Some(ZoneScale {
                classic_reduced: zone_scale? != 0,
            }),
        )?;
        Some(crate::PlayerBody {
            feet_offset: scaled.origin_height,
            height: 2.0 * scaled.origin_height,
            size: eq_client_assets::scale::TITANIUM.size(race, gender, size),
        })
    }

    /// Reuse the selected definition only within the same admission/race/gender.
    #[must_use]
    pub fn resized(self, identity: Identity) -> Option<Self> {
        (self.identity.session == identity.session
            && self.identity.class == identity.class
            && self.identity.form.0 == identity.form.0
            && self.identity.form.1 == identity.form.1
            && identity.form.2.is_finite())
        .then_some(Self { identity, ..self })
    }

    /// Resolve only complete fresh supported observations. An unavailable state
    /// cannot silently become an ordinary native mode or a generic capsule.
    #[must_use]
    pub fn query(self, observed: Observation) -> Option<Query> {
        self.body(observed).ok()
    }

    /// The body this move walks as: the program's sphere, or the capsule
    /// with the reason for it.
    ///
    /// # Errors
    ///
    /// The reason the capsule stands in.
    pub fn body(self, observed: Observation) -> Result<Query, Capsule> {
        if !crate::generations::installed(observed.client).body_sphere {
            return Err(Capsule::Generation(observed.client));
        }
        if !self.identity.same(observed.identity) {
            return Err(Capsule::StaleModel);
        }
        let (race, gender, size) = self.identity.form;
        let scaled = self
            .parameters
            .titanium_player(
                race,
                gender,
                self.identity.class,
                size,
                Some(ZoneScale {
                    classic_reduced: observed.zone_scale.ok_or(Capsule::Unobserved)? != 0,
                }),
            )
            .ok_or(Capsule::NoDimensions)?;
        // Every posture is the same body, which the program steps each tick
        // whatever the player does: the radius never reads the posture, the
        // lift is withheld only while ducking or in 0x78 (0x489a32), and
        // only ducking needs less room (0x48bb83). A second shape for one of
        // them would rest at another height on a slope, and sitting down
        // would itself be a move.
        let posture = match observed.posture.ok_or(Capsule::Unobserved)? {
            PostureState::Standing => 0x64,
            PostureState::Frozen => 0x66,
            PostureState::Looting | PostureState::Bandaging => 0x69,
            PostureState::Sitting => 0x6e,
            PostureState::Ducking => 0x6f,
            PostureState::Lying => 0x73,
            posture @ PostureState::Unknown(_) => return Err(Capsule::Posture(posture)),
        };
        // eqgame.exe 0x489b0a-0x489b87, 0x43a292-0x43a2cb,
        // 0x47cae6-0x47cb02: origin region -> actor state byte.
        // eqgame.exe 0x47a741-0x47a778: supported classic forms take zero;
        // other race/mode branches remain [I] at this adapter's admission gate.
        let state = LiftState {
            posture,
            actor: Some(observed.region.ok_or(Capsule::Unobserved)?.0),
            spawn: Some(0),
        };
        let standing_lift = SweepSphere::titanium(
            race,
            scaled.origin_height,
            scaled.radius,
            LiftState {
                posture: 0x64,
                actor: Some(0),
                spawn: Some(0),
            },
        )
        .ok_or(Capsule::NoDimensions)?
        .lift;
        let sphere = SweepSphere::titanium(race, scaled.origin_height, scaled.radius, state)
            .ok_or(Capsule::NoDimensions)?;
        let sphere = BodySphere::new(sphere.radius, scaled.origin_height, sphere.lift)
            .ok_or(Capsule::NoDimensions)?;
        let stand = scaled.origin_height;
        Ok(Query {
            sphere,
            scaled,
            standing_lift,
            ducked: posture == 0x6f,
            need: if posture == 0x6f {
                stand + 1.0
            } else {
                2.0 * stand
            },
            probe: HeadroomProbe {
                floor_radius: stand * 0.1,
                ceiling_radius: scaled.radius,
                floor_bias: 0.001,
                floor_offset: 0.0,
                retreat: 0.001,
                permits_missing_floor: matches!(observed.zone, Some(0x47 | 0x4b | 0x96)),
                permits_missing_ceiling: true,
            },
        })
    }
}
#[cfg(test)]
mod tests;
