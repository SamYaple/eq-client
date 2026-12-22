//! A walk the player starts from the map. It is an ordinary run of one
//! `walk_to` step, so it takes the same routes, doors, pads and lifts as a
//! script's walk does, and the player's own movement ends it the same way. One
//! a script picks on the map is that same step, taken by the script itself.
use super::{PlaceDestination, QueuedStep, RunLength, Script, Step};
use bevy::prelude::Vec3;
use std::time::Duration;

/// Why a walk ended when the player moved.
pub(crate) const TAKEN_OVER: &str = "walk interrupted by character movement input";

/// Long enough to cross the largest zone on foot, waits for lifts included. A
/// walk that gets nowhere ends well before this, by its own stall check.
const LONGEST: Duration = Duration::from_mins(30);

impl Script {
    /// A run that walks to `destination`, ending within `range` of it.
    pub(crate) fn walk_from_map(
        destination: PlaceDestination,
        range: f32,
        config: &crate::ViewerConfig,
        online: bool,
    ) -> Self {
        let mut script = Self::new(vec![Step::WalkPlace {
            destination,
            range,
            duration: LONGEST,
        }])
        .local_session(config.local_session)
        .offline_preview(!online)
        .run_length(RunLength::Unlimited);
        script.progress.source = "# A walk started from the map".into();
        script
    }

    /// Walks to a place this script's own click picked on the map, before
    /// anything else it does.
    pub(crate) fn walk_next(&mut self, destination: PlaceDestination, range: f32) {
        let line = self.progress.line();
        // The click has paused at this line already, where a breakpoint is.
        self.debug.skip = line;
        self.steps.push_front(QueuedStep {
            step: Step::WalkPlace {
                destination,
                range,
                duration: LONGEST,
            },
            line,
        });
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
