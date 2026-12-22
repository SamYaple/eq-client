//! The rider's floor-sweep link to a received carrier.
use super::Drawn;
use eq_client_core::movement::{CarrierSample, Carriers, carrier_local, carrier_world};
use eq_client_core::{WorldPosition, movement::CollisionWorld};
use glam::{Quat, Vec3};
use std::time::Instant;

/// The frame and world point used by the last locally submitted sample.
#[derive(Clone, Copy, Debug)]
pub struct Riding {
    /// The carrier report the rider is tied to: its spawn and incarnation.
    pub sample: CarrierSample,
    /// The carrier's pose the rider's local place is measured in.
    pub pose: WorldPosition,
    /// The rider's place in the world under that pose.
    pub position: WorldPosition,
}

impl Riding {
    /// Applies the carrier's motion since the previous pass before the
    /// rider's own step, including yaw. Replaced actors never inherit riders.
    pub fn carried(self, carriers: &Carriers, now: Instant) -> Option<Self> {
        let report = carriers.latest(self.sample.spawn_id)?;
        let sample = report.sample();
        if sample.incarnation != self.sample.incarnation {
            return None;
        }
        let local = carrier_local(self.pose, self.position);
        let pose = report.pose(now);
        Some(Self {
            sample,
            pose,
            position: carrier_world(pose, local),
        })
    }
}

/// Which boat frame the accepted display queue uses. Its pose is updated
/// after drawing, so detaching can put the whole queue back in world space.
#[derive(Clone, Copy, Debug)]
pub struct DisplayFrame {
    /// The carrier report the display queue is tied to.
    pub sample: CarrierSample,
    /// The carrier's pose the queue's local places are measured in.
    pub pose: WorldPosition,
}

/// The world position and heading of a drawn place.
pub fn position(transform: Drawn) -> WorldPosition {
    let forward = transform.rotation * Vec3::Z;
    let heading = eq_client_core::world_heading(forward.x.atan2(forward.z));
    eq_client_core::world_position(transform.translation.to_array(), heading)
}

/// A drawn place moved from the world into the frame of a carrier at `pose`.
pub fn to_local(pose: WorldPosition, transform: Drawn) -> Drawn {
    let local = carrier_local(pose, position(transform));
    Drawn {
        translation: Vec3::from_array(eq_client_core::render_position(local)),
        rotation: Quat::from_rotation_y(eq_client_core::render_heading(local.heading)),
        ..transform
    }
}

/// A drawn place moved from the frame of a carrier at `pose` back into the world.
pub fn to_world(pose: WorldPosition, transform: Drawn) -> Drawn {
    let world = carrier_world(pose, position(transform));
    Drawn {
        translation: Vec3::from_array(eq_client_core::render_position(world)),
        rotation: Quat::from_rotation_y(eq_client_core::render_heading(world.heading)),
        ..transform
    }
}

/// Where the program's floor sweep ends, its target z of -32767
/// (0x48a0fc's 0xc6fffe00, read R49-27 (d)).
const SWEEP_END: f32 = -32767.0;

/// How far below `feet` the floor sweep looks for the first floor: down to
/// `SWEEP_END`.
pub fn sweep_depth(feet: Vec3) -> f32 {
    (feet.y - SWEEP_END).max(0.05)
}

/// Refreshes the carrier link on each floor probe, as the program's floor
/// sweep does on every move step: the first floor under the feet, however
/// far down, links the rider when it is a carrier's (0x48a0fc, 0x42cf54,
/// read R49-27 (d)). So a body in the air over the deck stays linked, and
/// one over the water or the dock is not; walking off, despawn or
/// unavailable geometry unlinks. eqgame.exe 0x48a252 clears the link for
/// this probe; 0x42cf54 sets it from the contacted carrier. The 600-unit
/// nearby update query at 0x445412 does not bound this floor contact.
/// \[I] Other generations retain this sweep until their own path is read.
/// The carrier `current` links
/// stays the link while any part of the footprint is over it
/// ([`CollisionWorld::spawn_floor_keeping`]).
pub fn under(
    world: &CollisionWorld,
    carriers: &Carriers,
    feet: Vec3,
    current: Option<u16>,
    now: Instant,
) -> Option<(CarrierSample, WorldPosition)> {
    let (id, _) = world.spawn_floor_keeping(feet, 0.01, sweep_depth(feet), current)?;
    let report = carriers.latest(id)?;
    let pose = report.pose(now);
    Some((report.sample(), pose))
}

#[cfg(test)]
mod tests;
