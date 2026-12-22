//! Which physics moved the player, and why the frame fell back.
//!
//! The rule itself is [`State::rules_out`]. This says what a producer adds
//! to it, a frame it could not start or finish, and writes one log line when
//! the choice changes.

use super::{Duration, Instant, debug};
use eq_client_core::movement::SurfaceDecline;
use eq_client_core::movement::physics::{Physics, State};

/// The shortest time between two log lines. A choice that flips every frame
/// at a boundary writes one line a second with the number of changes.
const LOG_INTERVAL: Duration = Duration::from_secs(1);

/// Why a physics did not take a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// This state rules it out.
    State(State),
    /// The table lets it, but it could not take this frame.
    Declined(&'static str),
    /// The surface trial gave the stroke up.
    Surface(SurfaceDecline),
}

/// What moved the player, and why nothing nearer the program did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    /// What moved them.
    pub physics: Physics,
    /// Why a swimmer's swim frame or a walker's ground frame did not.
    pub why: Option<Why>,
    /// Why a swimmer's surface trial did not.
    pub surface: Option<Why>,
}

impl Choice {
    /// The swim frame or the ground frame took the frame.
    pub(crate) const fn taken(physics: Physics) -> Self {
        Self {
            physics,
            why: None,
            surface: None,
        }
    }
}

/// The last choice, and the last one logged.
#[derive(Clone, Copy, Debug, Default)]
pub struct Choices {
    last: Option<Choice>,
    logged_at: Option<Instant>,
    /// The changes since the last line.
    changes: u32,
}

impl Choices {
    /// What moved the player last.
    #[must_use]
    pub const fn last(&self) -> Option<Choice> {
        self.last
    }

    /// Notes what moves the player this frame and logs a change.
    pub(crate) fn observe(&mut self, choice: Choice, now: Instant) {
        if let Some(changes) = self.due(choice, now) {
            debug!(
                target: "eq_client_render::motion::physics",
                physics = ?choice.physics, why = ?choice.why, surface = ?choice.surface, changes,
                "What moves the player changed"
            );
        }
    }

    /// The number of changes a line written now speaks for, or None where no
    /// line is due.
    fn due(&mut self, choice: Choice, now: Instant) -> Option<u32> {
        if self.last != Some(choice) {
            self.last = Some(choice);
            self.changes = self.changes.saturating_add(1);
        }
        let waits = self
            .logged_at
            .is_some_and(|at| now.saturating_duration_since(at) < LOG_INTERVAL);
        if self.changes == 0 || waits {
            return None;
        }
        self.logged_at = Some(now);
        Some(std::mem::take(&mut self.changes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GROUND: Choice = Choice::taken(Physics::Ground);
    const JUMP: Choice = Choice {
        physics: Physics::Ordinary,
        why: Some(Why::State(State::Jumping)),
        surface: None,
    };

    #[test]
    fn a_change_is_logged_once_and_a_steady_choice_never_again() {
        let start = Instant::now();
        let mut choices = Choices::default();
        assert_eq!(choices.due(GROUND, start), Some(1));
        for frame in 1..200 {
            let now = start + Duration::from_millis(16) * frame;
            assert_eq!(choices.due(GROUND, now), None);
        }
        let now = start + Duration::from_secs(10);
        assert_eq!(choices.due(JUMP, now), Some(1));
        assert_eq!(choices.last(), Some(JUMP));
    }

    #[test]
    fn a_choice_that_flips_every_frame_logs_one_line_a_second_with_the_count() {
        let start = Instant::now();
        let mut choices = Choices::default();
        let lines: Vec<u32> = (0..250)
            .filter_map(|frame: u32| {
                let choice = if frame.is_multiple_of(2) {
                    GROUND
                } else {
                    JUMP
                };
                choices.due(choice, start + Duration::from_millis(10) * frame)
            })
            .collect();
        assert_eq!(lines, [1, 100, 100]);
    }

    #[test]
    fn the_choice_that_settles_inside_the_interval_is_logged_when_it_ends() {
        let start = Instant::now();
        let mut choices = Choices::default();
        assert_eq!(choices.due(GROUND, start), Some(1));
        let soon = start + Duration::from_millis(16);
        assert_eq!(choices.due(JUMP, soon), None);
        assert_eq!(choices.due(JUMP, start + Duration::from_millis(500)), None);
        assert_eq!(choices.due(JUMP, start + LOG_INTERVAL), Some(1));
    }
}
