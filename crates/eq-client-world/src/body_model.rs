//! Admission/form-bound model parameters, installed only with the drawn model.
use bevy::prelude::{Component, Vec3};
use eq_client_assets::{body::DefinitionRadius, regions::ZoneRegions, ui::InstalledClient};
use eq_client_core::world::ClientWorld;
use eq_client_movement::body_model::{Identity, NativeBody, Observation, Query};
use std::path::Path;

/// The player's native body read from the installed client's model data. Its
/// size follows the zone's classic model scale flag as the world holds it now
/// ([`Self::query`]), so it never matters whether the body or the zone's
/// header came first.
#[derive(Clone, Copy, Component)]
pub struct Selected {
    source: NativeBody,
}

/// The admitted character's session, class and form, or None before admission.
#[must_use]
pub fn identity(world: &ClientWorld) -> Option<Identity> {
    Some(Identity {
        session: world.session_id()?,
        class: world.player()?.class?,
        form: world.player_form()?,
    })
}

/// Reads the native body for the drawn model where the installed client
/// supplies body definitions; None where it does not or a part is missing.
#[must_use]
pub fn load(
    directory: &Path,
    definition: Option<DefinitionRadius>,
    key: Option<&str>,
    identity: Identity,
    client: InstalledClient,
) -> Option<Selected> {
    if !eq_client_state::generations::installed(client).body_definitions {
        return None;
    }
    let text = std::fs::read_to_string(directory.join("Resources").join("moddat.ini")).ok()?;
    Some(Selected {
        source: NativeBody::read(definition, &text, key?, identity)?,
    })
}
// [I] The host has no native actor mount link. Use only its resolved
// summon-buff proxy; unknown buff data cannot establish unmounted geometry.
/// Whether a buff mounts the player; None while any buff's effects are unknown.
#[must_use]
pub fn mount_state(
    world: &ClientWorld,
    spells: Option<&eq_client_state::spell_names::SpellNames>,
) -> Option<bool> {
    use eq_client_core::world::SpellCatalog;
    let mut unknown = world.buffs().slots().is_none();
    for spell in world.buffs().spells() {
        match spells.and_then(|spells| spells.effect_ids(spell)) {
            Some(effects) if effects.contains(&113) => return Some(true),
            Some(_) => (),
            None => unknown = true,
        }
    }
    (!unknown).then_some(false)
}

impl Selected {
    /// A body read elsewhere.
    #[cfg(any(test, feature = "testing"))]
    #[must_use]
    pub const fn testing(source: NativeBody) -> Self {
        Self { source }
    }

    /// The dry body query for this frame, or None where a carrier, a surface
    /// run, flight, a mount or a missing input leaves the body unselected.
    #[must_use]
    pub fn frame(
        self,
        online: eq_client_movement::Online<'_>,
        controls: &eq_client_movement::Controls,
        (client, permissions, mounted): (
            InstalledClient,
            Option<eq_client_core::movement::MovementOptions>,
            Option<bool>,
        ),
    ) -> Option<Query> {
        // A lift's rider remains with the lift's own path. Missing permission
        // inputs and fresh flight/mount choices cannot select the dry body. A
        // boat's rider is this same body: the program has one move, and its
        // carrier link (actor +0x158) selects no other (eqgame.exe 0x48acef).
        if permissions?.fly || mounted? || controls.carrier.riding.is_some() {
            return None;
        }
        // A swimmer whose surface run lifts the origin out of the water keeps
        // the swimmer's body until the run ends. The program has one body for
        // both; here the two differ in height, and a run ends when its body
        // changes (6.663).
        if controls.water.surface.active() {
            return None;
        }
        let world = online.world();
        let origin = controls
            .ground
            .current
            .filter(|_| {
                controls
                    .ground
                    .basis(world.session_id(), controls.now())
                    .is_some()
            })
            .map(|frame| frame.position)
            .or_else(|| world.player().map(|player| player.position))?;
        let origin = Vec3::from_array(eq_client_core::render_position(origin));
        // A body the server placed just under a floor has its origin in no
        // region. Its floor probe starts above the origin; so does this.
        self.query(client, world, online.regions, origin)
            .or_else(|| {
                let probe = controls.vertical.airborne.as_ref()?.placement_probe()?;
                self.query(client, world, online.regions, origin + Vec3::Y * probe)
            })
    }
    /// The body's dimensions at the zone's scale; None before its header.
    #[cfg(any(test, feature = "testing"))]
    #[must_use]
    pub fn dimensions(self, world: &ClientWorld) -> Option<eq_client_movement::PlayerBody> {
        self.source.dimensions(world.classic_model_scale_flag())
    }
    /// The same body for the character's current form.
    #[must_use]
    pub fn resized(self, world: &ClientWorld) -> Option<Self> {
        Some(Self {
            source: self.source.resized(identity(world)?)?,
        })
    }
    /// The body query at `origin`, at the zone's scale now, where this client
    /// allows it.
    #[must_use]
    pub fn query(
        self,
        client: InstalledClient,
        world: &ClientWorld,
        regions: &ZoneRegions,
        origin: Vec3,
    ) -> Option<Query> {
        let player = world.player()?;
        let region = regions.kind_at(origin.to_array())?;
        // [I] Existing swimming/flight/mount controllers keep their own shapes;
        // this adapter selects only the independently supported dry body path.
        if region.is_liquid() {
            return None;
        }
        self.source.query(Observation {
            identity: identity(world)?,
            client,
            zone_scale: world.classic_model_scale_flag(),
            region: Some(region),
            posture: world.posture(player.spawn_id),
            zone: world.zone_number(),
        })
    }
}
