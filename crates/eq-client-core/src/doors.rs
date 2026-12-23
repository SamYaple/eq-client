//! Doors as the client shows them: the server's definitions and actions, plus
//! the motion and returns that clients do on their own.
use crate::movement::MAX_GROUNDED_STEP;
use crate::{GameDialect, WorldPosition};
pub use eq_network_game::doors::titanium::{Slide, Solidity, Vertical};
pub use eq_network_game::doors::{
    Door, DoorAnswer, DoorCommand, DoorRadius, DoorUpdate, Doors, decode, eqmac, titanium,
};
use std::collections::BTreeMap;
use std::time::Instant;

/// Server door actions; inverted doors swap them.
const OPEN: u8 = 2;
const CLOSE: u8 = 3;

/// Server door definitions/actions with generation-selected local motion and
/// return timing: Titanium's own door rules ([`titanium`]), `EQMac`'s hinge.
#[derive(Clone, Debug)]
pub struct DoorTable {
    doors: Doors,
    closing: BTreeMap<u8, Instant>,
    generation: GameDialect,
    hinges: BTreeMap<u8, eqmac::Hinge>,
    lifts: titanium::Lifts,
    zone_id: u16,
}

impl Default for DoorTable {
    fn default() -> Self {
        Self {
            doors: Doors::default(),
            closing: BTreeMap::new(),
            generation: GameDialect::Titanium,
            hinges: BTreeMap::new(),
            lifts: titanium::Lifts::default(),
            zone_id: 0,
        }
    }
}

impl DoorTable {
    /// Current definitions in stable door-ID order.
    #[must_use]
    pub fn entries(&self) -> &BTreeMap<u8, Door> {
        self.doors.entries()
    }

    /// The zone's number, which a few of Titanium's door rules name.
    pub const fn set_zone(&mut self, zone_id: u16) {
        self.zone_id = zone_id;
    }

    /// The zone's number, as the admission gave it; 0 before one.
    #[must_use]
    pub const fn zone_id(&self) -> u16 {
        self.zone_id
    }

    /// Applies a Titanium server update with its own motion and returns.
    pub fn apply(&mut self, update: &DoorUpdate, now: Instant) {
        self.apply_for(update, now, GameDialect::Titanium);
    }

    /// Applies the selected generation's definition/action and local motion rules.
    pub fn apply_for(&mut self, update: &DoorUpdate, now: Instant, generation: GameDialect) {
        if self.generation != generation {
            self.closing.clear();
            self.hinges.clear();
            self.lifts.clear();
            self.generation = generation;
        }
        self.doors.apply(update);
        if crate::generations::dialect(generation).tracks_hinges {
            self.apply_hinges(update, now);
            return;
        }
        match update {
            DoorUpdate::RemoveAll => {
                self.closing.clear();
                self.lifts.clear();
            }
            DoorUpdate::Spawn(doors) => {
                for door in doors {
                    self.lifts.spawned(door, now);
                    self.schedule(door.id, now);
                }
            }
            DoorUpdate::Move { id, .. } => {
                if let Some(door) = self.doors.entries().get(id) {
                    self.lifts.moved(door, now);
                }
                self.schedule(*id, now);
            }
        }
    }

    fn apply_hinges(&mut self, update: &DoorUpdate, now: Instant) {
        match update {
            DoorUpdate::RemoveAll => self.hinges.clear(),
            DoorUpdate::Spawn(doors) => {
                for door in doors {
                    if let Some(hinge) = eqmac::Hinge::new(door, now) {
                        self.hinges.insert(door.id, hinge);
                    } else {
                        self.hinges.remove(&door.id);
                    }
                }
            }
            DoorUpdate::Move { id, action } => {
                if let Some(door) = self
                    .doors
                    .entries()
                    .get(id)
                    .filter(|door| eqmac::ordinary(door))
                {
                    if let Some(hinge) = self.hinges.get_mut(id) {
                        hinge.action(*action, now);
                    } else if let Some(hinge) = eqmac::Hinge::new(door, now) {
                        self.hinges.insert(*id, hinge);
                    }
                } else {
                    self.hinges.remove(id);
                }
            }
        }
    }

    /// Whether the definition belongs to this generation's supported use path.
    /// This is not evidence that the server will unlock or accept a click.
    #[must_use]
    pub fn supports_use(&self, id: u8) -> bool {
        self.doors.entries().get(&id).is_some_and(|door| {
            let rules = crate::generations::dialect(self.generation);
            if !rules.door_use_built {
                false
            } else if rules.tracks_hinges {
                eqmac::ordinary(door)
            } else {
                // The program's click routine returns at once for open
                // types 54-56: nothing is sent or said (0x4906c5, read R37 a).
                id != u8::MAX && !(54..=56).contains(&door.open_type)
            }
        })
    }

    /// Distance to an ordinary usable door, under this generation's reach and
    /// local movement guard. No command is queued and no door state is predicted.
    #[must_use]
    pub fn use_distance(&self, id: u8, position: WorldPosition, now: Instant) -> Option<f32> {
        if !self.supports_use(id) {
            return None;
        }
        // A generation with no use path was refused above (`supports_use`).
        let reach = if crate::generations::dialect(self.generation).tracks_hinges {
            let mut hinge = self.hinges.get(&id)?.clone();
            hinge.tick(now);
            if !hinge.settled() {
                return None;
            }
            eq_network_game::reach::EQMAC.doors
        } else {
            eq_network_game::reach::TITANIUM.doors
        };
        let door = self.doors.entries().get(&id)?;
        // A door is reached at its origin where it stands now, within 20, as
        // the session checks a click with no point: the Use key's, a
        // script's. A mouse click names the point it hit and the session
        // measures from it, within the player's size and 20, as the program
        // does (read R16b, R16e; checklist 6.530); this is stricter.
        let at = WorldPosition {
            z: door.position.z + self.lifts.offset(id, now).unwrap_or(0.0),
            ..door.position
        };
        if !reach.admits(position, at) {
            return None;
        }
        let flat = (at.x - position.x).hypot(at.y - position.y);
        Some(if reach.flat {
            flat
        } else {
            flat.hypot(at.z - position.z)
        })
    }

    /// How far a Titanium vertical door stands from its placed height at `now`.
    #[must_use]
    pub fn lift_offset(&self, id: u8, now: Instant) -> Option<f32> {
        self.lifts.offset(id, now)
    }

    /// Titanium's vertical doors as this table steps them.
    #[must_use]
    pub const fn lifts(&self) -> &titanium::Lifts {
        &self.lifts
    }

    /// Whether this door supplies a moving floor the player can ride.
    #[must_use]
    pub fn is_rideable_lift(&self, id: u8) -> bool {
        self.solidity(id).floor && self.lifts.motion(id).is_some()
    }

    /// The doors whose use may move lift `id`, itself first: with it, the
    /// levers of its own kind, which rise and sink too little to carry anyone.
    /// Which lift a lever moves is the server's to know: nothing sent says.
    pub fn lift_movers(&self, id: u8) -> impl Iterator<Item = &Door> {
        let kind = self.entries().get(&id);
        let levers = self.entries().values().filter(move |door| {
            door.id != id
                && kind.is_some_and(|lift| lift.open_type == door.open_type)
                && self
                    .lifts
                    .motion(door.id)
                    .is_some_and(|motion| motion.travel.abs() <= MAX_GROUNDED_STEP)
        });
        kind.into_iter().chain(levers)
    }

    /// Whether door `id` holds the player up and stops them walking: the
    /// program's rule on Titanium, and both on a generation whose rule is not
    /// read (`EQMac`, recording checklist 6.425, and `RoF2`).
    #[must_use]
    pub fn solidity(&self, id: u8) -> Solidity {
        if crate::generations::dialect(self.generation).solidity_by_open_type {
            self.doors
                .entries()
                .get(&id)
                .map_or(Solidity::BOTH, |door| {
                    Solidity::of(door.open_type, self.zone_id)
                })
        } else {
            Solidity::BOTH
        }
    }

    /// The ordinary `EQMac` hinge's local pose; unsupported mechanisms have none.
    #[must_use]
    pub fn hinge_fraction(&self, id: u8) -> Option<f32> {
        self.hinges.get(&id).map(eqmac::Hinge::fraction)
    }

    /// When door `id` goes back to its rest by itself, if it is away from it
    /// and does so without another click.
    #[must_use]
    pub fn returns_at(&self, id: u8) -> Option<Instant> {
        self.closing.get(&id).copied()
    }

    /// Whether any door is due to close by `now`.
    #[must_use]
    pub fn closes_due(&self, now: Instant) -> bool {
        self.closing.values().any(|at| *at <= now)
            || self.hinges.values().any(|hinge| hinge.return_due(now))
    }

    /// Advances local motion and returns doors whose local delay has expired.
    /// Any resulting table action is presentation state, not server evidence.
    pub fn close_due(&mut self, now: Instant) {
        for (&id, hinge) in &mut self.hinges {
            let before = hinge.endpoint();
            hinge.tick(now);
            if before != hinge.endpoint() {
                // Local return animation, as for Titanium's closing below.
                // This is presentation state, not a received server action.
                let action = if hinge.endpoint() { OPEN } else { CLOSE };
                self.doors.apply(&DoorUpdate::Move { id, action });
            }
        }
        let due: Vec<u8> = self
            .closing
            .iter()
            .filter(|(_, at)| **at <= now)
            .map(|(id, _)| *id)
            .collect();
        for id in due {
            self.closing.remove(&id);
            if let Some(door) = self.doors.entries().get(&id) {
                // Local presentation of the program's own return, not a
                // received server action. The vertical motion already turns
                // back at this time inside the lift's own steps.
                let action = titanium::return_action(door);
                self.doors.apply(&DoorUpdate::Move { id, action });
                if let Some(door) = self.doors.entries().get(&id) {
                    self.lifts.moved(door, now);
                }
            }
        }
    }

    /// Times Titanium's own return of a door away from its rest (0x48faa5).
    /// Types 40 and 45 return by a click the session sends, and wait for the
    /// server's action (read R1c).
    fn schedule(&mut self, id: u8, now: Instant) {
        match self
            .doors
            .entries()
            .get(&id)
            .filter(|door| !titanium::returns_by_click(door))
            .and_then(|door| {
                // A vertical door's own return runs from where it stood
                // ([`titanium::Lifts::returns_at`]); the others' from rest.
                if self.lifts.motion(id).is_some() {
                    self.lifts.returns_at(id)
                } else {
                    titanium::returns_at(door, now)
                }
            }) {
            Some(at) => self.closing.insert(id, at),
            None => self.closing.remove(&id),
        };
    }
}

#[cfg(test)]
mod tests;
