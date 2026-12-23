//! Observed motion played with its accepted sample. Velocity selects poses;
//! positions preserve the traversed arc and optionally describe frame history.
//! Neither changes the physics, permissions or position-update schedule.

use super::{DiagonalAlong, MovementMode};
use glam::{Vec2, Vec3};

/// Motion at the drawn point of an own-player sample, in units a second.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Snapshot {
    /// The horizontal velocity, in units a second.
    pub horizontal: Vec2,
    /// The vertical velocity, in units a second.
    pub vertical: f32,
    /// What the player held ahead or back at that moment.
    pub forward: Forward,
}

/// The forward input a moment was moved by, as the program keeps it beside
/// the velocity (its spawn +0x48): the ground clip follows both, never the
/// strafe (0x44fa8f, 0x4868ee).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Forward {
    /// Neither: standing, strafing alone, or sliding on after a release.
    #[default]
    None,
    /// The run.
    Run,
    /// The walk.
    Walk,
    /// Backing up.
    Back,
}

impl Forward {
    /// The forward part of a held movement.
    pub(crate) const fn of(mode: MovementMode) -> Self {
        match mode {
            MovementMode::Strafe(_) => Self::None,
            MovementMode::Walk => Self::Walk,
            MovementMode::Backward => Self::Back,
            MovementMode::GroundedDiagonal(diagonal) => match diagonal.along {
                DiagonalAlong::Run => Self::Run,
                DiagonalAlong::Walk => Self::Walk,
                DiagonalAlong::Backward { .. } => Self::Back,
            },
            MovementMode::Forward
            | MovementMode::Fall
            | MovementMode::Swim
            | MovementMode::Shoreline(_) => Self::Run,
        }
    }
}

/// The height one physics step moved the feet by, inside a sample. The
/// physics move the height once a step, wherever the step falls among the
/// pieces a sample is walked in, so a piece with no step in it would be
/// drawn flat and the next one steep. The step's height is drawn over the
/// step's length after it happened instead: display only, behind the
/// simulation and never ahead of a collision-checked point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rise {
    /// When the piece that holds the step began and ended, in seconds on
    /// the sample's clock: the recorded positions spread the height over it.
    piece: (f32, f32),
    /// When the step happened.
    at: f32,
    height: f32,
}

impl Rise {
    /// What drawing adds to the recorded height at `seconds`: nothing before
    /// the piece, the step's height taken back out of the piece, and put in
    /// again over the step's length from when it happened.
    pub(crate) fn lag(self, seconds: f32) -> f32 {
        let (from, until) = self.piece;
        let recorded = ((seconds - from) / (until - from).max(f32::EPSILON)).clamp(0.0, 1.0);
        let drawn = ((seconds - self.at) / STEP).clamp(0.0, 1.0);
        self.height * (drawn - recorded)
    }

    /// Whether all of the height is drawn at `seconds`.
    pub(crate) fn drawn(self, seconds: f32) -> bool {
        seconds >= self.at + STEP
    }

    /// The same rise on a clock that started `seconds` later.
    pub(crate) fn earlier(self, seconds: f32) -> Self {
        Self {
            piece: (self.piece.0 - seconds, self.piece.1 - seconds),
            at: self.at - seconds,
            ..self
        }
    }
}

/// The length the height of one physics step is drawn over: the step's own.
const STEP: f32 = eq_client_core::movement::PROGRAM_STEP_SECONDS;

/// The velocity history of one collision-checked sample. Interpolating its
/// snapshots preserves a short rising pose even when the sample's endpoint
/// has already passed it. No animation event or minimum hold is introduced.
#[derive(Clone, Debug, Default)]
pub struct Path {
    velocities: Vec<(f32, Snapshot)>,
    /// The sample's positions by their time in it, in seconds.
    pub positions: Vec<(f32, Vec3)>,
    physical_arc: bool,
    rises: Vec<Rise>,
    #[cfg(any(test, feature = "testing"))]
    pub(crate) test_steps: Vec<(Vec3, Vec3)>,
}

impl Path {
    /// Adds the velocities at `seconds` into the sample.
    pub fn push(&mut self, seconds: f32, snapshot: Snapshot) {
        self.velocities.push((seconds, snapshot));
    }

    /// Notes the forward input the whole sample was moved by, and for a
    /// step whose way there was not watched the velocity it had in all.
    pub(crate) fn moved_by(&mut self, forward: Forward, velocity: Vec3) {
        if self.velocities.is_empty() {
            self.push(
                0.0,
                Snapshot {
                    horizontal: Vec2::new(velocity.x, velocity.z),
                    ..Snapshot::default()
                },
            );
        }
        for (_, snapshot) in &mut self.velocities {
            snapshot.forward = forward;
        }
    }

    /// The velocities at `seconds` into the sample, between the snapshots
    /// around it.
    pub fn at(&self, seconds: f32) -> Option<Snapshot> {
        let &(mut before, mut snapshot) = self.velocities.first()?;
        for &(after, next) in self.velocities.iter().skip(1) {
            if seconds < after {
                let share = ((seconds - before) / (after - before)).clamp(0.0, 1.0);
                return Some(Snapshot {
                    horizontal: snapshot.horizontal.lerp(next.horizontal, share),
                    vertical: snapshot.vertical + (next.vertical - snapshot.vertical) * share,
                    forward: snapshot.forward,
                });
            }
            before = after;
            snapshot = next;
        }
        Some(snapshot)
    }

    /// Retains a genuine completed wet-frame origin for accepted playback.
    /// A proposed or refused prefix must never enter the display queue.
    pub(crate) fn completed_position(&mut self, seconds: f32, origin: Vec3) {
        self.positions.push((seconds, origin));
        self.physical_arc = true;
    }

    /// Adds a position at `seconds` into the sample. An airborne one makes
    /// the positions an arc to play.
    pub fn position(&mut self, seconds: f32, position: Vec3, airborne: bool) {
        self.positions.push((seconds, position));
        self.physical_arc |= airborne;
    }

    /// Notes that the piece from `piece.0` to `piece.1` holds a physics
    /// step that moved the feet `height` up, `since` seconds before the
    /// piece ended.
    pub(crate) fn rise(&mut self, piece: (f32, f32), since: f32, height: f32) {
        if height != 0.0 {
            self.rises.push(Rise {
                piece,
                at: (piece.1 - since).clamp(piece.0, piece.1),
                height,
            });
        }
    }

    /// The step rises to draw with this path, where its positions play
    /// between `from` and `to`; none where they do not.
    pub(crate) fn rises(&self, from: Vec3, to: Vec3) -> &[Rise] {
        if self.plays(from, to) {
            &self.rises
        } else {
            &[]
        }
    }

    /// Convert measured feet to the actor origin once, keeping the exact
    /// accepted endpoints. A clipped zone-line endpoint drops this path.
    pub fn origins(&mut self, offset: f32, from: Vec3, to: Vec3, span: f32) {
        for (_, position) in &mut self.positions {
            position.y += offset;
        }
        if let Some(first) = self.positions.first_mut() {
            first.1 = from;
        }
        if let Some(&(at, last)) = self.positions.last() {
            if at < span {
                self.positions.push((span, last));
            }
            if let Some(last) = self.positions.last_mut() {
                *last = (span, to);
            }
        }
    }

    /// Ends the positions where they first come `most` across from their
    /// start, and gives that point; None when they never pass it by more than
    /// rounding does.
    pub(crate) fn hold(&mut self, most: f32) -> Option<Vec3> {
        /// Half of what the session forgives a sample.
        const ROUNDING: f32 = 0.005;
        let flat = |v: Vec3| Vec2::new(v.x, v.z);
        let start = self.positions.first()?.1;
        let past = self
            .positions
            .iter()
            .position(|&(_, at)| flat(at - start).length() > most + ROUNDING)?;
        let ((left, from), (reached, to)) = (self.positions[past - 1], self.positions[past]);
        // The part of the way at which it is just that far.
        let (gone, way) = (flat(from - start), flat(to - from));
        let (a, b) = (way.length_squared(), gone.dot(way));
        let c = gone.length_squared() - most * most;
        let share = ((b.mul_add(b, -(a * c)).max(0.0).sqrt() - b) / a).clamp(0.0, 1.0);
        let end = from.lerp(to, share);
        self.positions.truncate(past);
        self.positions.push((left + (reached - left) * share, end));
        Some(end)
    }

    pub(crate) fn has_positions(&self) -> bool {
        self.physical_arc && self.positions.len() >= 2
    }

    /// Drops the positions and the step rises, so that nothing plays.
    pub fn clear_positions(&mut self) {
        self.positions.clear();
        self.rises.clear();
        self.physical_arc = false;
    }

    /// Whether the positions play between `from` and `to`: they hold an
    /// arc and still start and end exactly there.
    fn plays(&self, from: Vec3, to: Vec3) -> bool {
        self.has_positions()
            && self.positions.first().is_some_and(|first| first.1 == from)
            && self.positions.last().is_some_and(|last| last.1 == to)
    }

    pub(crate) fn position_at(&self, seconds: f32, from: Vec3, to: Vec3) -> Option<Vec3> {
        if !self.plays(from, to) {
            return None;
        }
        for pair in self.positions.windows(2) {
            if seconds < pair[1].0 {
                let share = ((seconds - pair[0].0) / (pair[1].0 - pair[0].0)).clamp(0.0, 1.0);
                return Some(pair[0].1.lerp(pair[1].1, share));
            }
        }
        Some(to)
    }

    pub(crate) fn map_positions(&mut self, mut map: impl FnMut(Vec3) -> Vec3) {
        for (_, position) in &mut self.positions {
            *position = map(*position);
        }
    }

    pub(crate) fn history(
        &self,
        from: eq_client_core::WorldPosition,
        to: eq_client_core::WorldPosition,
    ) -> Option<eq_client_core::movement::MovementPath> {
        if !self.has_positions() {
            return None;
        }
        let mut points: Vec<_> = self
            .positions
            .iter()
            .map(
                |&(seconds, position)| eq_client_core::movement::MovementPoint {
                    elapsed: std::time::Duration::from_secs_f32(seconds),
                    position: eq_client_core::world_position(position.to_array(), to.heading),
                },
            )
            .collect();
        points.first_mut()?.position = from;
        points.last_mut()?.position = to;
        eq_client_core::movement::MovementPath::new(points).ok()
    }
}

#[cfg(test)]
mod tests;
