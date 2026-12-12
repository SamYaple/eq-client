use super::Actor;
use bevy::prelude::*;
use eq_client_assets::spells::effects::{Origin, Placement, Slot};
use eq_client_core::world::ClientWorld;
use std::collections::HashMap;

/// Current named-point translations, not an estimate from model bounds.
pub(super) struct Body {
    origin: Vec3,
    points: [Option<Vec3>; 10],
}

#[derive(Default)]
pub(super) struct Scene<'a> {
    /// Engine-free injected snapshots; empty and unallocated in the live path.
    pub(super) bodies: HashMap<Actor, Body>,
    pub(super) terrain: Option<&'a crate::scene_collision::TerrainSurface>,
    pub(super) origin: Option<&'a dyn Fn(Actor) -> Option<Vec3>>,
    pub(super) point: Option<&'a dyn Fn(Actor, u8) -> Option<Vec3>>,
}

#[derive(Clone, Copy)]
pub(super) enum Anchor {
    Fixed(Vec3),
    Model { owner: Actor, point: Option<u8> },
}

impl Anchor {
    pub(super) fn position(self, scene: &Scene<'_>) -> Option<Vec3> {
        match self {
            Self::Fixed(at) => Some(at),
            Self::Model { owner, point } => {
                let origin = scene.origin(owner)?;
                point.map_or(Some(origin), |slot| scene.point(owner, slot))
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Selected {
    Fixed(Vec3),
    Actor,
    Named(u8),
}

impl Selected {
    fn position(self, scene: &Scene<'_>, owner: Actor) -> Option<Vec3> {
        match self {
            Self::Fixed(at) => Some(at),
            Self::Actor => scene.origin(owner),
            Self::Named(slot) => scene.point(owner, slot),
        }
    }
}

pub(super) fn position(world: &ClientWorld, actor: Actor) -> Option<Vec3> {
    if !actor.current(world) {
        return None;
    }
    let at = if actor.incarnation.is_none() {
        world.player()?.position
    } else {
        world.spawn(actor.id)?.state.position
    };
    Some(Vec3::from_array(eq_client_core::render_position(at)))
}

pub(super) fn source_level(world: &ClientWorld, first: Option<Actor>) -> u8 {
    // eqgame.exe 0x495cc9..0x495cf9.
    first
        .filter(|actor| actor.current(world))
        .and_then(|actor| {
            if actor.incarnation.is_none() {
                world.player().map(|player| player.level)
            } else {
                let state = &world.spawn(actor.id)?.state;
                (state.kind == eq_client_core::SpawnKind::Player).then_some(state.level)
            }
        })
        .unwrap_or(1)
}

impl Scene<'_> {
    fn origin(&self, owner: Actor) -> Option<Vec3> {
        self.bodies
            .get(&owner)
            .map(|body| body.origin)
            .or_else(|| self.origin?(owner))
    }

    fn point(&self, owner: Actor, slot: u8) -> Option<Vec3> {
        match self.bodies.get(&owner) {
            Some(body) => body.points.get(usize::from(slot)).copied().flatten(),
            None => self.point?(owner, slot),
        }
    }

    pub(super) fn at(&self, owner: Actor, placement: Placement, supplied: Vec3) -> Option<Vec3> {
        placement.resolve(
            supplied,
            Some(self.origin(owner)?),
            |slot| self.point(owner, slot),
            |_| None,
        )
    }

    pub(super) fn attach(
        &self,
        world: &ClientWorld,
        slot: &Slot,
        first: Option<Actor>,
        second: Option<Actor>,
        supplied: Option<Vec3>,
    ) -> Option<(Actor, Anchor)> {
        // eqgame.exe 0x495d45..0x495eee.
        let fixed = supplied.and_then(|at| Some((first.or(second)?, Anchor::Fixed(at))));
        let actor = |owner| Some((owner, position(world, owner)?));
        // [I] These routes provide no object graphics context. Do not infer one
        // from a target ID or manufacture the special callers' position vector.
        let selected = Origin::from_number(slot.origin)?.select(
            fixed.map(|(owner, anchor)| (owner, None, anchor)),
            first
                .and_then(actor)
                .map(|(owner, at)| (owner, Some(at), Anchor::Fixed(at))),
            None,
            second
                .and_then(actor)
                .map(|(owner, at)| (owner, Some(at), Anchor::Fixed(at))),
        )?;
        let (owner, Some(initial), fallback) = selected else {
            return Some((selected.0, selected.2));
        };
        if self.origin(owner).is_none() {
            return Some((owner, fallback));
        }
        let selected = slot.placement.resolve(
            Selected::Fixed(initial),
            Some(Selected::Actor),
            |n| self.point(owner, n).map(|_| Selected::Named(n)),
            |horizontal| {
                // eqgame.exe 0x495e8f..0x495eeb, 0x48a6bf..0x48a6ef.
                // [I] The existing terrain adapter is not a claim about the native
                // cached sphere query's radius, callback filters or miss sentinel.
                let height = self
                    .terrain?
                    .height_below(initial.x, initial.z, initial.y + 0.1)?;
                let horizontal = horizontal.position(self, owner)?;
                Some(Selected::Fixed(Vec3::new(
                    horizontal.x,
                    height,
                    horizontal.z,
                )))
            },
        )?;
        // EQGraphicsDX9.dll 0x10060a40..0x10060add: follow the chosen point;
        // do not run the initial fallback search again on every frame.
        let anchor = match selected {
            Selected::Fixed(at) => Anchor::Fixed(at),
            Selected::Actor => Anchor::Model { owner, point: None },
            Selected::Named(point) => Anchor::Model {
                owner,
                point: Some(point),
            },
        };
        Some((owner, anchor))
    }
}

#[cfg(test)]
mod binding;
#[cfg(test)]
mod tests;
