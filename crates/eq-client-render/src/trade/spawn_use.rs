//! Scene right-clicks reuse the trade/loot paths and otherwise consider the
//! clicked entity, then, on Titanium, inspect a player (6.644). None of it
//! changes the target.
use super::{BANKER_CLASS, MERCHANT_CLASS, TradeState, merchant_reach, open_shop};
use crate::{
    online::OnlineState,
    outbox::Outbox,
    windows::{Shown, WindowId},
};
use eq_client_assets::ui::InstalledClient;
use eq_client_core::abilities::SkillCommand;
use eq_client_core::combat::CombatCommand;
use eq_client_core::inspection::InspectCommand;
use eq_client_core::{
    Capability, ClientCommand, SpawnKind, purchases::ADVENTURE_MERCHANT_CLASS, world::ClientWorld,
};

#[derive(Clone, Copy)]
pub(super) enum Use {
    Loot(u16),
    Trade(u16),
    /// A boat the program lets the player take or let go (read R35).
    Boat(u16),
    /// A player too far to inspect: the program's line 0x305a names them
    /// (read R49-16).
    TooFarToInspect(u16),
}

impl Use {
    pub(super) const fn id(self) -> u16 {
        match self {
            Self::Loot(id) | Self::Trade(id) | Self::Boat(id) | Self::TooFarToInspect(id) => id,
        }
    }
}

/// The program's inspect reach: a player 20 or more away (3D) is too far
/// (Titanium 0x498a66 against [0x644368], read R49-16).
const INSPECT_REACH: f32 = 20.0;

/// The program's line for a player too far to inspect, %1 their name
/// (read R49-16; the fallback's words are this client's).
pub(super) const TOO_FAR_TO_INSPECT: u32 = 0x305a;

/// The program's boat race (read R35 (b): race 141, an NPC; race 502 is not
/// tested there).
const BOAT_RACE: u32 = 141;

/// Whether an interaction with this spawn goes to the program's boat
/// branch, where the session offers boat control: a visible race-141 NPC.
/// Whether the player stands on it is the piloting system's check; the
/// branch has no distance test (R35 (b)).
pub(crate) fn boat(world: &ClientWorld, id: u16) -> bool {
    world.can(Capability::BoatControl)
        && world.spawn(id).is_some_and(|spawn| {
            spawn.state.kind == SpawnKind::Npc
                && spawn.state.race == BOAT_RACE
                && !spawn.state.invisible
        })
}

fn eligible(world: &ClientWorld, client: InstalledClient, id: u16) -> Result<Use, &'static str> {
    let spawn = world
        .spawn(id)
        .map(|spawn| &spawn.state)
        .filter(|spawn| !spawn.invisible)
        .ok_or("Interaction target is no longer available")?;
    let player = world.player().ok_or("Enter the world first")?;
    if matches!(spawn.kind, SpawnKind::NpcCorpse | SpawnKind::PlayerCorpse) {
        // The session's loot guard owns corpse reach.
        return world
            .can(Capability::Looting)
            .then_some(Use::Loot(id))
            .ok_or(crate::outbox::UNAVAILABLE);
    }
    let capability = match (spawn.kind, spawn.class) {
        (SpawnKind::Npc, Some(MERCHANT_CLASS)) => Capability::Trading,
        (SpawnKind::Npc, Some(ADVENTURE_MERCHANT_CLASS)) => Capability::PointPurchases,
        (SpawnKind::Npc, Some(BANKER_CLASS)) => Capability::Inventory,
        (SpawnKind::Npc, class) if crate::training::is_guildmaster(class) => Capability::Training,
        _ => return Err("Target a merchant, banker, trainer or corpse"),
    };
    if !world.can(capability) {
        return Err(crate::outbox::UNAVAILABLE);
    }
    if merchant_reach(client).is_some_and(|reach| !reach.admits(player.position, spawn.position)) {
        return Err("Interaction target is out of reach");
    }
    Ok(Use::Trade(id))
}

impl TradeState {
    /// Opens an ordinary service without retargeting, toggling another
    /// service closed, or falling back to consideration.
    pub(crate) fn script_interact(
        &mut self,
        online: &mut OnlineState,
        outbox: &Outbox,
        shown: &mut Shown,
        client: InstalledClient,
        (admission, id, revision): (u64, u16, u64),
    ) -> Result<(), &'static str> {
        let world = online.world();
        if !world.in_world() || world.session_id() != Some(admission) {
            return Err("Interaction needs the current admission");
        }
        let spawn = world
            .spawn(id)
            .filter(|spawn| {
                world.target().selected == Some(id)
                    && !world.target_stale()
                    && spawn.revision == revision
            })
            .ok_or("Interaction target changed or is no longer available")?;
        if world.busy() || world.opening_shop().is_some() || shown.is_open(WindowId::Bank) {
            return Err("Close or settle the current transaction before opening another");
        }
        let service = eligible(world, client, id)?;
        let stamp = outbox.stamp(world).map_err(crate::outbox::Refusal::text)?;
        match (service, spawn.state.class) {
            (Use::Loot(id), _) => self.open_loot(online, outbox, stamp, id),
            (Use::Trade(id), Some(ADVENTURE_MERCHANT_CLASS)) => {
                crate::purchases::open_adventure(world, outbox, id)
            }
            (Use::Trade(id), Some(MERCHANT_CLASS)) => {
                let own_id = world.player().ok_or("Enter the world first")?.spawn_id;
                open_shop(online, outbox, stamp, id, own_id)
            }
            (Use::Trade(_), Some(BANKER_CLASS)) => {
                shown.open(WindowId::Bank);
                Ok(())
            }
            (Use::Trade(trainer), class) if crate::training::is_guildmaster(class) => outbox
                .send(
                    world,
                    ClientCommand::Skill(stamp.on(SkillCommand::Train {
                        request: eq_client_core::training::TrainingRequest::Open { trainer },
                    })),
                )
                .map_err(crate::outbox::Refusal::text),
            // `eligible` never names a boat or an inspection: the script's
            // boat interaction goes to the piloting request before this
            // (`script.rs`).
            (Use::Trade(_) | Use::Boat(_) | Use::TooFarToInspect(_), _) => {
                Err("Target a merchant, banker, guildmaster or corpse")
            }
        }
    }

    /// Queues an explicit scene click in the admission where it was made.
    pub(crate) fn right_click(&mut self, world: &ClientWorld, id: u16) {
        self.right_clicked = world.session_id().map(|session| (session, id));
    }

    /// Consumes before any early return, so a dead/old/removed click cannot
    /// act after recovery or against another admission's reused spawn ID.
    pub(super) fn take_right_click(
        &mut self,
        world: &ClientWorld,
        client: InstalledClient,
        outbox: &Outbox,
        inspect_others: bool,
    ) -> Option<Use> {
        let (session, id) = self.right_clicked.take()?;
        if world.session_id() != Some(session) || !world.in_world() {
            return None;
        }
        if let Ok(service) = eligible(world, client, id) {
            return Some(service);
        }
        // After the services, the program tries its boat branch, which
        // considers nothing (read R35 (a), (d)).
        if boat(world, id) {
            return Some(Use::Boat(id));
        }
        let player = world.player()?;
        // The player's own spawn skips the consider and goes straight to
        // the inspect (read R49-16e).
        let own = id == player.spawn_id;
        let spawn = if own {
            None
        } else {
            let spawn = &world.spawn(id)?.state;
            if spawn.invisible {
                return None;
            }
            // Consider has no interaction-radius requirement. The normal
            // outbox/session path owns capability, admission and spawn
            // checks.
            if matches!(spawn.kind, SpawnKind::Npc | SpawnKind::Player) {
                let _ = outbox.post(world, |stamp| {
                    ClientCommand::Combat(stamp.on(CombatCommand::Consider {
                        own_id: player.spawn_id,
                        target_id: id,
                    }))
                });
            }
            Some(spawn)
        };
        // The program's tail (0x4a73d9): only with Inspect Others on and
        // nothing on the cursor ([0x905d24]+0x10 == 0, read R49-16 (b)) does
        // it call 0x498a66, which acts on a player, or the player themself:
        // within 20 it inspects, and only at 20 or more does it say line
        // 0x305a. With the option off or an item held, nothing is said.
        let cursor_empty = !world
            .inventory()
            .items()
            .contains_key(&eq_client_core::inventory::InventorySlot::CURSOR);
        if !(client.right_click_inspects()
            && inspect_others
            && cursor_empty
            && spawn.is_none_or(|spawn| spawn.kind == SpawnKind::Player))
        {
            return None;
        }
        let near = spawn.is_none_or(|spawn| {
            let (here, there) = (&player.position, &spawn.position);
            let distance_squared = (here.x - there.x).powi(2)
                + (here.y - there.y).powi(2)
                + (here.z - there.z).powi(2);
            distance_squared < INSPECT_REACH.powi(2)
        });
        if !near {
            return Some(Use::TooFarToInspect(id));
        }
        let _ = outbox.post(world, |stamp| {
            ClientCommand::Inspect(stamp.on(InspectCommand::Spawn { spawn_id: id }))
        });
        None
    }
}

#[cfg(test)]
mod tests;
