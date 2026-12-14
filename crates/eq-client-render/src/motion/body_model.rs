//! Admission/form-bound model parameters, installed only with the drawn model.
use bevy::prelude::{Component, Vec3};
use eq_client_assets::{body::DefinitionRadius, regions::ZoneRegions, ui::InstalledClient};
use eq_client_core::world::ClientWorld;
use eq_client_movement::body_model::{Identity, NativeBody, Observation, Query};
use std::path::Path;

#[derive(Clone, Copy, Component)]
pub(crate) struct Selected {
    source: NativeBody,
    scaled_by: Option<u32>,
}

pub(crate) fn identity(world: &ClientWorld) -> Option<Identity> {
    Some(Identity {
        session: world.session_id()?,
        class: world.player()?.class?,
        form: world.player_form()?,
    })
}

pub(crate) fn load(
    directory: &Path,
    definition: Option<DefinitionRadius>,
    key: Option<&str>,
    identity: Identity,
    (client, flag): (InstalledClient, Option<u32>),
) -> Option<Selected> {
    match client {
        InstalledClient::Titanium => {}
        InstalledClient::EqMac | InstalledClient::Rof2 => return None,
    }
    let text = std::fs::read_to_string(directory.join("Resources").join("moddat.ini")).ok()?;
    Some(Selected {
        source: NativeBody::read(definition, &text, key?, identity)?,
        scaled_by: flag,
    })
}
// [I] The host has no native actor mount link. Use only its resolved
// summon-buff proxy; unknown buff data cannot establish unmounted geometry.
pub(crate) fn mount_state(
    world: &ClientWorld,
    spells: Option<&crate::spellbook::SpellNames>,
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
    pub(crate) fn frame(
        self,
        online: eq_client_movement::Online<'_>,
        controls: &eq_client_movement::Controls,
        (client, permissions, mounted): (
            InstalledClient,
            Option<eq_client_core::movement::MovementOptions>,
            Option<bool>,
        ),
    ) -> Option<Query> {
        // Linked origins remain with the carrier owner. Missing permission
        // inputs and fresh flight/mount choices cannot select the dry body.
        if permissions?.fly
            || mounted?
            || controls.carrier.riding.is_some()
            || controls.carrier.boat.is_some()
            || controls.ground.carrier().is_some()
        {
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
    #[cfg(test)]
    pub(crate) fn dimensions(self) -> Option<crate::PlayerBody> {
        self.source.dimensions(self.scaled_by)
    }
    pub(crate) fn resized(self, world: &ClientWorld) -> Option<Self> {
        Some(Self {
            source: self.source.resized(identity(world)?)?,
            scaled_by: world.classic_model_scale_flag(),
        })
    }
    pub(crate) fn query(
        self,
        client: InstalledClient,
        world: &ClientWorld,
        regions: &ZoneRegions,
        origin: Vec3,
    ) -> Option<Query> {
        match world.generation() {
            eq_client_core::GameDialect::Titanium => (),
            eq_client_core::GameDialect::EqMac | eq_client_core::GameDialect::Rof2 => return None,
        }
        if self.scaled_by != world.classic_model_scale_flag() {
            return None;
        }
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
            zone_scale: self.scaled_by,
            region: Some(region),
            posture: world.posture(player.spawn_id),
            zone: world.zone_number(),
        })
    }
}

#[cfg(test)]
mod tests;
