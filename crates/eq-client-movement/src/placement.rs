//! A local safety hold for a received placement with no supported path down.
use super::PlayerBody;
use eq_client_core::{
    WorldPosition,
    movement::{CollisionWorld, LiquidContact},
};
use glam::Vec3;
use std::time::{Duration, Instant};
use tracing::warn;

/// The retained below-floor hold for the `RoF2` movement policy.
pub(crate) const fn uses_hold(client: super::InstalledClient) -> bool {
    match client {
        super::InstalledClient::Rof2 => true,
        super::InstalledClient::Titanium | super::InstalledClient::EqMac => false,
    }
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
            self.last = Some(ServerPlacement {
                admission_id,
                position,
                source,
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
