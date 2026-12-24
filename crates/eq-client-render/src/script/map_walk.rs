//! A walk the player starts from the map. It is an ordinary run of one
//! `walk_to` step, or one `travel_to` step where it goes to another zone, so it
//! takes the same routes, doors, pads and lifts as a script's walk does, and
//! the player's own movement ends it the same way. One a script picks on the
//! map is that same step, taken by the script itself.
use super::{PlaceDestination, QueuedStep, RunLength, Script, Step};
use bevy::prelude::Vec3;
use eq_client_core::zones;
use std::time::Duration;

/// Why a walk ended when the player moved.
pub(crate) const TAKEN_OVER: &str = "walk interrupted by character movement input";

/// Long enough to cross the largest zone on foot, waits for lifts included. A
/// walk that gets nowhere ends well before this, by its own stall check.
const LONGEST: Duration = Duration::from_mins(30);
/// As long as a script's `travel_to` may take.
const LONGEST_TRIP: Duration = Duration::from_hours(3);

/// The step that walks to `destination`, ending within `range` of it.
pub(crate) const fn to_place(destination: PlaceDestination, range: f32) -> Step {
    Step::WalkPlace {
        destination,
        range,
        duration: LONGEST,
    }
}

/// The step that walks to the zone with this number and stops just inside it.
pub(crate) fn to_zone(zone: u16) -> Step {
    Step::Travel {
        zone: zones::short_name(u32::from(zone))
            .unwrap_or_default()
            .to_owned(),
        place: None,
        timeout: LONGEST_TRIP,
    }
}

impl Script {
    /// A run of this one walk.
    pub(crate) fn walk_from_map(walk: Step, config: &crate::ViewerConfig, online: bool) -> Self {
        let mut script = Self::new(vec![walk])
            .local_session(config.local_session)
            .offline_preview(!online)
            .run_length(RunLength::Unlimited);
        script.progress.source = "# A walk started from the map".into();
        script
    }

    /// Takes this walk, which the script's own click picked on the map, before
    /// anything else it does.
    pub(crate) fn walk_next(&mut self, walk: Step) {
        let line = self.progress.line();
        // The click has paused at this line already, where a breakpoint is.
        self.debug.skip = line;
        self.steps.push_front(QueuedStep { step: walk, line });
        self.map_walk = true;
    }

    /// Whether the walk this script picked on the map is not over yet.
    pub(crate) const fn walks_from_map(&self) -> bool {
        self.map_walk
    }

    /// The waypoints a walk still has ahead, the next one first; empty while
    /// it has no route yet.
    pub(crate) fn way_ahead(&self) -> impl DoubleEndedIterator<Item = Vec3> + '_ {
        self.route
            .iter()
            .flat_map(eq_client_core::movement::Route::points_ahead)
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod trip_tests;
