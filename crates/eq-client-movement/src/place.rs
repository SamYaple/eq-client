//! The input system's sixth phase: the body a sample moves, the world it
//! meets, and where the carriers left it.

use super::enter::Entered;
use super::ready::Ready;
use super::{
    Capability, ClientCommand, CollisionWorld, Drawn, Fix, Held, InputReads, InputWrites,
    PendingKind, PlayerBody, Ride, Vec3, Viewing, ZoningCommand, boats, frame, melee, ride,
};

/// What a sample starts from.
pub(crate) struct Placed<'a> {
    pub body: &'a PlayerBody,
    pub drawn: &'a Drawn,
    pub camera: Viewing,
    /// The player as the session last accepted them.
    pub accepted: &'a eq_client_core::PlayerState,
    /// The frame's collision world: the player's own, else the zone's.
    pub base: &'a CollisionWorld,
    /// The world the sample meets where it differs from `base`: a ducked
    /// body's height, liquid that bears a walker, or doors that moved into
    /// the body and let it out.
    pub world: Option<CollisionWorld>,
    /// The server's placement holds a falling body where it is.
    pub placement_blocked: bool,
    pub carry: Carry,
}

impl Placed<'_> {
    /// The world the sample meets.
    pub(crate) fn world(&self) -> &CollisionWorld {
        self.world.as_ref().unwrap_or(self.base)
    }
}

/// Where the carriers left the player since the last sample.
#[derive(Clone, Copy)]
pub(crate) struct Carry {
    /// Boats and lifts carry the player this sample.
    pub carried: bool,
    /// The boat the player rides, moved on to now.
    pub boat: Option<boats::Riding>,
    /// The boat's spawn.
    pub linked: Option<u16>,
    /// Where the session has the player, or the boat has carried them.
    pub carried_position: eq_client_core::WorldPosition,
    /// The body's origin, raised by a lift's rise.
    pub origin: Vec3,
    /// The feet, raised by a lift's rise.
    pub feet: Vec3,
    pub ride: Ride,
}

/// Finds the body and its world in the order the system always had it: the
/// body and collision gate, a ducked body's world, the placement hold, the
/// carriers, liquid that bears a walker, and doors that let the body out.
/// None means the frame ends here, with `Controls::sample.held` saying why.
pub(crate) fn place<'a>(
    reads: &'a InputReads,
    writes: &mut InputWrites,
    entered: &Entered,
    settled: &'a Ready,
) -> Option<Placed<'a>> {
    let Entered {
        trace_melee,
        client,
        flying,
        ..
    } = *entered;
    let Ready { posture, .. } = *settled;
    let Ready { own_world, .. } = settled;
    let InputReads {
        online,
        collision,
        qol,
        spawned,
        viewing,
        ..
    } = reads;
    let InputWrites { controls, .. } = writes;
    let moving_world = own_world.as_ref().or(*collision);
    let (Some((body, drawn)), Some(camera), Some(base), Some(accepted)) = (
        spawned.as_ref(),
        *viewing,
        moving_world,
        online.world().player(),
    ) else {
        if trace_melee {
            melee::held("body_or_collision_unavailable");
        }
        controls.sample.held = Some(Held::NoBody);
        return None;
    };
    // Only the shape changes while ducked. Keep the existing liquid probes,
    // feet offset and body component unchanged, including the standing shape.
    let ducked_world = super::stance::ducked_world(base, client, online.world(), body, posture);
    let world = ducked_world.as_ref().unwrap_or(base);
    let placement_blocked = held_in_place(reads, writes, entered, settled, world, body, accepted);
    let InputWrites { controls, .. } = writes;
    if placement_blocked && controls.granted.speed.is_none() {
        // A fall grant still needs the geometry guard. Readiness reports
        // the withdrawn movement grant before the placement hold.
        controls.vertical.jump = None;
        controls.sample.held = Some(Held::Withdrawn);
        return None;
    }
    let carry = carry(
        reads,
        writes,
        entered,
        settled,
        placement_blocked,
        accepted,
        body,
    );
    let Carry { carried, feet, .. } = carry;
    let surface_world = if frame::walks_on_liquid(
        carried,
        qol.on(Fix::JesusMode),
        online.world().can(Capability::GameplayDepartures),
    ) {
        world.with_liquid_support(feet, body.height)
    } else {
        None
    };
    let world = surface_world.as_ref().unwrap_or(world);
    // A door that moved into the body, such as a lift landing around a
    // player beside it, does not hold them in (recording checklist 6.439).
    let released_world = if frame::releases_doors(placement_blocked, flying) {
        world.releasing_overlapped_doors(feet, body.height)
    } else {
        None
    };
    Some(Placed {
        body,
        drawn,
        camera,
        accepted,
        base,
        world: released_world.or(surface_world).or(ducked_world),
        placement_blocked,
        carry,
    })
}

/// Last submitted underworld check. Continued falling alone does not rearm a refusal.
pub struct UnderworldCheck {
    lowest: f32,
    stand: f32,
    point_revision: u64,
    pub(super) refused: Option<std::time::Instant>,
}

impl UnderworldCheck {
    /// A brief retry interval covers worker state that the client cannot observe.
    fn cooling_down(&self, lowest: f32, stand: f32, points: u64, now: std::time::Instant) -> bool {
        self.lowest.to_bits() == lowest.to_bits()
            && self.stand.to_bits() == stand.to_bits()
            && self.point_revision == points
            && self.refused.is_some_and(|refused| {
                now.saturating_duration_since(refused) < std::time::Duration::from_secs(1)
            })
    }
}

/// Check the last accepted origin before an owner starts its next frame.
pub(crate) fn underworld(
    reads: &InputReads,
    writes: &mut InputWrites,
    entered: &Entered,
    settled: &Ready,
) -> bool {
    let world = reads.online.world();
    if !crate::generations::installed(entered.client).underworld_read {
        return false;
    }
    let (Some(heights), Some(player), Some((body, _))) =
        (world.zone_heights(), world.player(), reads.spawned.as_ref())
    else {
        return false;
    };
    let stand = super::stance::stand_height(entered.client, world, body);
    if let Some(landing) = writes.controls.vertical.underworld_floor
        && let Some(collision) = reads.collision
    {
        writes.controls.vertical.underworld_floor = None;
        if player.position == landing {
            // The safe origin stays verbatim. Query its floor from Z+1 with
            // the same downward sphere as a same-zone placement (0x48a0fc).
            let origin = Vec3::from_array(eq_client_core::render_position(landing));
            let floor = collision
                .pad_arrival(origin, stand)
                .and_then(|arrival| arrival.floor());
            tracing::debug!(
                ?landing,
                ?floor,
                "Probed the floor at the Titanium underworld safe point"
            );
        }
    }
    if world.classic_model_scale_flag().is_none()
        || !heights.underworld.is_finite()
        || !stand.is_finite()
        || stand <= 0.
        || player.position.z - stand >= heights.underworld
    {
        writes.controls.vertical.underworld_check = None;
        return false;
    }
    let point_revision = if world.zone_number() == Some(0x47) {
        world.zone_line_zones_revision()
    } else {
        0
    };
    if writes
        .controls
        .vertical
        .underworld_check
        .as_ref()
        .is_some_and(|check| {
            check.cooling_down(heights.underworld, stand, point_revision, settled.now)
        })
    {
        return false;
    }
    writes.controls.sample.held = Some(Held::Waiting);
    if writes.controls.sample.pending.is_none() {
        let mut check = UnderworldCheck {
            lowest: heights.underworld,
            stand,
            point_revision,
            refused: None,
        };
        match writes.outbox.post(world, |s| {
            ClientCommand::Zoning(s.on(ZoningCommand::CheckUnderworld))
        }) {
            Ok(()) => {
                writes
                    .controls
                    .wait_for(entered.session_id, settled.now, PendingKind::Underworld);
            }
            Err(reason) => {
                writes.controls.send_failed(reason);
                check.refused = Some(settled.now);
            }
        }
        writes.controls.vertical.underworld_check = Some(check);
    }
    true
}

/// Whether the server's placement holds a falling body where it is.
fn held_in_place(
    reads: &InputReads,
    writes: &mut InputWrites,
    entered: &Entered,
    settled: &Ready,
    world: &CollisionWorld,
    body: &PlayerBody,
    accepted: &eq_client_core::PlayerState,
) -> bool {
    let Entered { client, flying, .. } = *entered;
    let Ready { now, .. } = *settled;
    let InputReads { online, .. } = reads;
    let InputWrites { controls, said, .. } = writes;
    super::placement::uses_hold(client)
        && !flying
        && controls.vertical.airborne.is_some()
        && controls.sample.placement.holds(
            online.server_placement(),
            accepted.position,
            world,
            body,
            said,
            now,
        )
}

/// Moves the player on with the boat and the lift that carry them.
fn carry(
    reads: &InputReads,
    writes: &mut InputWrites,
    entered: &Entered,
    settled: &Ready,
    placement_blocked: bool,
    accepted: &eq_client_core::PlayerState,
    body: &PlayerBody,
) -> Carry {
    let Entered { flying, .. } = *entered;
    let Ready { now, swimming, .. } = *settled;
    let InputReads { online, lifts, .. } = reads;
    let InputWrites { controls, .. } = writes;
    let carried = frame::follows_carriers(placement_blocked, flying, swimming);
    let boat = if carried {
        controls
            .carrier
            .boat
            .and_then(|riding| riding.carried(online.world().carriers(), now))
    } else {
        None
    };
    if boat.is_none() {
        controls.carrier.boat = None;
    }
    let linked = boat.map(|riding| riding.sample.spawn_id);
    let carried_position = boat.map_or_else(
        || controls.stands(accepted.position),
        |riding| riding.position,
    );
    let origin = Vec3::from_array(eq_client_core::render_position(carried_position));
    let feet = origin - Vec3::Y * body.feet_offset;
    // The lift the last sample stood on has carried the feet by its own rise
    // since, however long the frame took, as the program's floor sweep
    // stands its rider on it each frame; one that sank leaves them to fall
    // at once (read R1).
    let ride = if carried {
        ride(
            *lifts,
            online.world().doors(),
            controls.carrier.riding.map(|(door, at, _)| (door, at)),
            now,
        )
    } else {
        Ride::default()
    };
    let (origin, feet) = (origin + Vec3::Y * ride.rise, feet + Vec3::Y * ride.rise);
    Carry {
        carried,
        boat,
        linked,
        carried_position,
        origin,
        feet,
        ride,
    }
}

/// Watches the zone lines for every frame, whatever moves the player on it,
/// and asks to cross one they have entered. None where it asked, or the ask
/// was refused: the frame ends there.
pub(crate) fn cross(
    reads: &InputReads,
    writes: &mut InputWrites,
    entered: &Entered,
    settled: &Ready,
) -> Option<()> {
    let Entered { session_id, .. } = *entered;
    let Ready { now, .. } = *settled;
    let InputReads {
        online,
        collision,
        spawned,
        ..
    } = reads;
    // Without the zone's own ground its lines are not in yet either.
    let (Some((body, _)), Some(base), Some(player)) = (
        spawned.as_ref(),
        settled.own_world.as_ref().or(*collision),
        online.world().player(),
    ) else {
        return Some(());
    };
    // A step may wait for an answer here; the line waits for it too.
    if writes.controls.sample.pending.is_some()
        || held_in_place(reads, writes, entered, settled, base, body, player)
    {
        return Some(());
    }
    let position = player.position;
    let line = online
        .regions
        .zone_line_at(eq_client_core::render_position(position));
    // A landing's cost goes first, as before any sample.
    if line.is_some() && !super::gate::settle_fall(reads, writes) {
        return None;
    }
    let Some(destination) = writes.controls.sample.boundary.observe(line) else {
        return Some(());
    };
    let InputWrites {
        outbox, controls, ..
    } = writes;
    if let Err(reason) = outbox.post(online.world(), |stamp| {
        ClientCommand::Zoning(stamp.on(ZoningCommand::CrossLine {
            destination,
            position,
        }))
    }) {
        controls.send_failed(reason);
        controls.sample.held = Some(Held::Refused);
    } else {
        controls.wait_for(session_id, now, PendingKind::Crossing);
        controls.sample.held = Some(Held::Gate);
    }
    None
}
