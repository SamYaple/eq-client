//! Own Titanium flight and levitation. The target receives a spell landing even when
//! only observers receive its change of appearance.

use super::{InstalledClient, Vec3, VerticalPhysics};
use eq_client_core::{
    movement::CollisionWorld,
    outfit::FlyMode,
    world::{ClientWorld, SpellCatalog},
};

/// Whether the local Titanium actor has received flight or levitation. Look up the
/// effect on the spells currently held so replacement and wear-off are
/// reflected on the next frame.
#[must_use]
pub fn active(
    client: InstalledClient,
    world: &ClientWorld,
    spells: Option<&dyn SpellCatalog>,
) -> bool {
    match (client, world.generation()) {
        (InstalledClient::Titanium, eq_client_core::GameDialect::Titanium) => (),
        (
            InstalledClient::Titanium,
            eq_client_core::GameDialect::EqMac | eq_client_core::GameDialect::Rof2,
        )
        | (InstalledClient::EqMac | InstalledClient::Rof2, _) => return false,
    }
    world.player().is_some_and(|player| {
        matches!(
            player.appearance.fly_mode,
            FlyMode::Flying | FlyMode::Levitating
        ) || spells.is_some_and(|spells| {
            world.buffs().spells().any(|id| {
                spells
                    .effect_ids(id)
                    .is_some_and(|effects| effects.contains(&57))
            })
        })
    })
}

/// Dry modes 1 and 2 share vertical damping. Only mode 2 has a settling force
/// measured from the actor origin to the floor. It suspends ordinary
/// gravity inside the lowest band. Retain the existing collision sweeps,
/// sample clock, negotiated speed limits and position authority.
pub(super) fn physics(
    walk: VerticalPhysics,
    state: &ClientWorld,
    world: &CollisionWorld,
    origin: Vec3,
    moving: bool,
) -> VerticalPhysics {
    // Titanium disables ordinary gravity for flight (0x47a661). The
    // floor pull at 0x4c04ff only applies to levitation. Keep damping
    // without granting the separate local flight controls.
    let suspended = VerticalPhysics {
        gravity: 0.0,
        air_factor: 0.625, // eqgame.exe 0x4c04cd
        steers_in_air: true,
        ..walk
    };
    if state
        .player()
        .is_some_and(|player| player.appearance.fly_mode == FlyMode::Flying)
    {
        return suspended;
    }

    // Titanium eqgame.exe 0x4c059d uses a 70-unit floor probe.
    let clearance = world
        .ground(origin, 0.0, 70.0)
        .map_or(70.0, |floor| origin.y - floor);
    // eqgame.exe 0x4c0617 supplies the moving bonus. The height comparison
    // and pull instructions are 0x4c061e/0x4c0630 (60, 0.3),
    // 0x4c063b/0x4c064b (30, 0.2), and 0x4c05f3/0x4c066f (15, 0.1).
    let movement = if moving { 0.05 } else { 0.0 };
    let pull = if clearance > 60.0 {
        0.3 + movement
    } else if clearance > 30.0 {
        0.2 + movement
    } else if clearance > 15.0 {
        0.1
    } else {
        0.0
    };
    VerticalPhysics {
        gravity: pull / eq_client_assets::falls::STEP_SECONDS.powi(2),
        ..suspended
    }
}
