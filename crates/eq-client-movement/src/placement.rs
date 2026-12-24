//! A local safety hold for a received placement with no supported path down.
use super::PlayerBody;
use eq_client_core::{
    WorldPosition,
    movement::{ArrivalFloor, CollisionWorld, LiquidContact},
};
use glam::Vec3;
use std::time::{Duration, Instant};
use tracing::warn;

/// The retained below-floor hold for the `RoF2` movement policy.
pub(crate) const fn uses_hold(client: super::InstalledClient) -> bool {
    crate::generations::installed(client).holds_below_floor
}

/// Last server-sourced placement for the current admission, not a move receipt.
#[derive(Clone, Copy, PartialEq)]
pub struct ServerPlacement {
    /// The admission it was received in.
    pub admission_id: u64,
    /// Where the server put the body.
    pub position: eq_client_core::WorldPosition,
    /// Which message put it there.
    pub source: PlacementSource,
    /// The entry this placement continues. An echo of the current position
    /// is still a position update, but does not put the player somewhere new.
    pub entry_revision: Option<u64>,
}

/// The message a server placement came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlacementSource {
    /// The zone-in's own position.
    Admission,
    /// A position update for the player's own spawn.
    PositionUpdate,
    /// A relocation inside the zone.
    SameZoneRelocation,
}

/// The server's placements of the player as the session's changes tell
/// them: the last one, and a count that tells one from the next.
#[derive(Clone, Copy, Default)]
pub struct Placements {
    last: Option<ServerPlacement>,
    observed: Option<WorldPosition>,
    revision: u64,
}

impl Placements {
    /// Takes one update's changes, with the world as it stands after them.
    /// A reset, an admission, a placement or a pad crossing counts; a reset
    /// forgets the last placement, and an admission or a placement in the
    /// current session becomes it.
    pub fn observe(
        &mut self,
        world: &eq_client_core::world::ClientWorld,
        changes: &eq_client_core::world::Changes,
    ) {
        if changes.reset.is_some()
            || changes.entered
            || changes.placed.is_some()
            || changes.local_pad.is_some()
            || changes.underworld_return.is_some()
        {
            self.revision = self.revision.wrapping_add(1);
        }
        if changes.reset.is_some() {
            self.last = None;
            self.observed = None;
        }
        if (changes.local_pad.is_some() || changes.underworld_return.is_some())
            && let Some(last) = &mut self.last
        {
            last.entry_revision = None;
        }
        if let Some(moved) = &changes.moved {
            self.observed = Some(moved.position);
        }
        let received = if let Some(position) = changes.placed {
            let source = if changes.same_zone_relocation {
                PlacementSource::SameZoneRelocation
            } else {
                PlacementSource::PositionUpdate
            };
            Some((position, source))
        } else if changes.entered {
            world
                .player()
                .map(|p| (p.position, PlacementSource::Admission))
        } else {
            None
        };
        if let Some((admission_id, (position, source))) = world.session_id().zip(received) {
            let entry_revision = if changes.entered {
                Some(self.revision)
            } else if source == PlacementSource::PositionUpdate
                && let (Some(last), Some(old)) = (self.last, self.observed)
                && last.admission_id == admission_id
                && (same_xyz(old, position)
                    || (last.source == PlacementSource::Admission
                        && crate::generations::dialect(world.generation()).packed_entry
                        && same_xyz(last.position, old)
                        && packed_entry(old, position)))
            {
                last.entry_revision
            } else {
                None
            };
            self.observed = Some(position);
            self.last = Some(ServerPlacement {
                admission_id,
                position,
                source,
                entry_revision,
            });
        }
    }

    /// The last server placement, while the world is connected in the
    /// session it was received in. It stays separate from local motion
    /// submissions.
    pub fn last(&self, world: &eq_client_core::world::ClientWorld) -> Option<ServerPlacement> {
        self.last
            .filter(|entry| world.connected() && world.session_id() == Some(entry.admission_id))
    }

    /// The count of placements and resets: a change breaks continuity for
    /// local hazards.
    pub const fn revision(&self) -> u64 {
        self.revision
    }
}

/// Titanium's explicit relocation floor probe starts one unit above the
/// received origin. Ordinary fall and stair rules use their own probes.
pub(crate) const TITANIUM_PLACEMENT_PROBE: f32 = 1.0;

/// Doors can change collision within an admission. A held placement gets a
/// new probe without making every frame pay for the footprint raycasts.
const RECHECK_INTERVAL: Duration = Duration::from_millis(500);

#[derive(Clone, Copy)]
enum Assessment {
    Clear,
    Held { recheck_at: Instant },
}

/// Caches the geometry check for the current received placement.
#[derive(Clone, Copy, Default)]
pub struct Check {
    result: Option<(ServerPlacement, Assessment)>,
    arrival: Option<Arrival>,
}

/// The decision and the climb still to make survive a new speed or a
/// correction at the same place, even when the falling body is replaced.
#[derive(Clone, Copy)]
struct Arrival {
    admission: u64,
    revision: Option<u64>,
    floor: ArrivalFloor,
}

pub(crate) fn arrive(
    reads: &super::InputReads,
    controls: &mut super::Controls,
    entered: &super::enter::Entered,
    swimming: bool,
    underworld: bool,
) {
    if !crate::generations::installed(entered.client).underworld_read {
        return;
    }
    let online = &reads.online;
    let state = online.world();
    let (Some(world), Some((body, _)), Some(player), Some(server)) = (
        reads.collision,
        reads.spawned.as_ref(),
        state.player(),
        online.server_placement(),
    ) else {
        return;
    };
    let check = &mut controls.sample.placement.arrival;
    let skip = if underworld {
        Some("underworld check")
    } else if entered.flying
        || player.appearance.fly_mode == eq_client_core::outfit::FlyMode::Flying
    {
        Some("flying")
    } else if swimming {
        Some("swimming")
    } else if server.entry_revision.is_none() {
        Some("moved inside the zone")
    } else {
        None
    };

    let air = controls.vertical.airborne.as_mut();
    if let Some(arrival) = check
        && arrival.admission == server.admission_id
        && (arrival.revision == server.entry_revision || server.entry_revision.is_none())
    {
        if arrival.floor.target().is_some() {
            if skip.is_some() {
                arrival.floor = ArrivalFloor::default();
            } else if let Some(air) = air {
                arrival.floor.exchange(air);
            }
        }
        return;
    }

    let limit = state.zone_heights().map(|zone| zone.underworld);
    let feet = Vec3::from_array(eq_client_core::render_position(player.position))
        - Vec3::Y * body.feet_offset;
    let mut floor = ArrivalFloor::default();
    if let Some(reason) = skip {
        floor.reason = reason;
    } else if !same_xyz(player.position, server.position) {
        floor.reason = "left the entry";
    } else {
        // A zone may finish loading before the player's shape or the
        // session's permission to fall arrives. Leave the choice open.
        if air.is_none() {
            return;
        }
        let Some(found) = ArrivalFloor::find(world, feet, limit) else {
            return;
        };
        floor = found;
    }
    tracing::info!(
        target: "eq_client_render::motion::placement",
        admission = server.admission_id, source = ?server.source,
        received_z = server.position.z, feet_z = feet.y, underworld = ?limit,
        below = ?floor.below, above = ?floor.above,
        rise_to = ?floor.target(), reason = floor.reason, "Zone entry ground"
    );
    if let Some(air) = air {
        floor.exchange(air);
    }
    *check = Some(Arrival {
        admission: server.admission_id,
        revision: server.entry_revision,
        floor,
    });
}

/// Keep unfinished rises even when a movement gate ended the frame early.
pub(crate) fn finish(controls: &mut super::Controls) {
    if let Some(air) = controls.vertical.airborne.as_mut()
        && air.arriving()
        && let Some(arrival) = &mut controls.sample.placement.arrival
    {
        arrival.floor.exchange(air);
    }
}

/// The first update can carry the full entry coordinates cut toward
/// zero to signed eighths. Compare with that one representable point:
/// even a nearer point in the next cell is a change of place.
fn packed_entry(entry: WorldPosition, update: WorldPosition) -> bool {
    [entry.x, entry.y, entry.z]
        .map(|value| (value * 8.0).trunc() / 8.0)
        .into_iter()
        .eq([update.x, update.y, update.z])
}

fn same_xyz(first: WorldPosition, second: WorldPosition) -> bool {
    [first.x, first.y, first.z]
        .into_iter()
        .eq([second.x, second.y, second.z])
}

impl Check {
    /// Holds travel while its starting point is still the suspect received
    /// placement and the installed geometry offers no way down. The retry
    /// deadline schedules another collision probe.
    pub fn holds(
        &mut self,
        server: Option<ServerPlacement>,
        position: WorldPosition,
        collision: &CollisionWorld,
        body: &PlayerBody,
        said: &mut Vec<eq_client_core::chat::Notice>,
        now: Instant,
    ) -> bool {
        let Some(server) = server.filter(|entry| same_xyz(entry.position, position)) else {
            self.result = None;
            return false;
        };
        let previous = self
            .result
            .filter(|(placement, _)| {
                placement.admission_id == server.admission_id
                    && same_xyz(placement.position, server.position)
            })
            .map(|(_, assessment)| assessment);
        match previous {
            Some(Assessment::Clear) => return false,
            Some(Assessment::Held { recheck_at }) if now < recheck_at => return true,
            _ => {}
        }
        let origin = Vec3::from_array(eq_client_core::render_position(position));
        let feet = origin - Vec3::Y * body.feet_offset;
        let floor = match collision.liquid_contact(feet, body.height) {
            LiquidContact::Unknown | LiquidContact::Unmarked => {
                collision.floor_above_placement(origin, TITANIUM_PLACEMENT_PROBE, body.size)
            }
            _ => None,
        }
        .filter(|_| !collision.liquid_below(feet));
        if let Some(floor) = floor.filter(|_| previous.is_none()) {
            warn!(
                target: "eq_client_render::motion::placement", admission = server.admission_id,
                source = ?server.source,
                received = ?server.position,
                installed_floor_z = floor,
                "Movement held below the installed floor"
            );
            said.push("The server placed you below the installed floor. Travel is paused.".into());
        }
        let assessment = if floor.is_some() {
            Assessment::Held {
                recheck_at: now + RECHECK_INTERVAL,
            }
        } else {
            Assessment::Clear
        };
        self.result = Some((server, assessment));
        floor.is_some()
    }
}
