//! A held keyboard turn owns facing each frame, separately from position playback.
use super::{TURN_STEPS_PER_SECOND, arc, boats, ramped_turn};
use std::time::{Duration, Instant};

/// Who steers a facing that no key turns.
#[derive(Clone)]
pub enum Source {
    /// A script's guidance, known by its run's token.
    Script(std::sync::Arc<()>),
    /// Melee positioning, known by what it was decided for.
    Melee {
        /// The session it was decided in.
        admission: u64,
        /// The attack intent it was decided for.
        attack: u64,
        /// The target request it was decided for.
        choice: u64,
    },
}

impl PartialEq for Source {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Script(a), Self::Script(b)) => std::sync::Arc::ptr_eq(a, b),
            (
                Self::Melee {
                    admission,
                    attack,
                    choice,
                },
                Self::Melee {
                    admission: other_admission,
                    attack: other_attack,
                    choice: other_choice,
                },
            ) => (admission, attack, choice) == (other_admission, other_attack, other_choice),
            _ => false,
        }
    }
}

/// A facing a held turn owns: the heading it has reached and who steers it.
pub struct Facing {
    /// The heading reached, in heading units.
    pub heading: f32,
    /// Whether the drawn model follows the heading this frame.
    pub follow: bool,
    /// Who steers it when no key does.
    pub source: Option<Source>,
    observed: Instant,
    carrier: Option<boats::DisplayFrame>,
    guidance: Option<(f32, Instant)>,
    consumed: bool,
}

impl Facing {
    /// A facing at rest at `heading`, on `carrier` when the body rides one.
    pub fn new(heading: f32, now: Instant, carrier: Option<boats::DisplayFrame>) -> Self {
        Self {
            heading,
            follow: false,
            source: None,
            observed: now,
            carrier,
            guidance: None,
            consumed: false,
        }
    }

    /// Natural carrier yaw remains distinct from the player's stopped turn.
    pub fn carry(&mut self, frame: Option<boats::DisplayFrame>) {
        if let (Some(old), Some(new)) = (self.carrier, frame)
            && old.sample.spawn_id == new.sample.spawn_id
            && old.sample.incarnation == new.sample.incarnation
        {
            self.heading = wrapped_heading(self.heading + arc(old.pose.heading, new.pose.heading));
        }
        self.carrier = frame;
    }

    /// Advances a key's turn: `turn` is its sign and when it was first held,
    /// `cap` the most it may turn. Any guidance and its source are dropped.
    pub fn observe(
        &mut self,
        now: Instant,
        first: Duration,
        turn: Option<(f32, Instant)>,
        cap: f32,
    ) {
        self.guidance = None;
        self.source = None;
        self.advance(now, first, turn, cap);
    }

    /// Guidance holds the same turn a player would hold, stopping at its goal.
    /// Goal reversals restart the ordinary ramp; waypoint changes in the same
    /// direction keep the hold. No second facing clock or rate is introduced.
    pub fn guide(&mut self, now: Instant, first: Duration, goal: f32, cap: f32) {
        let remaining = arc(self.heading, goal);
        let turn = if goal.is_finite() && remaining.abs() > 0.0001 {
            let sign = remaining.signum();
            Some(
                self.guidance
                    .filter(|(old, _)| *old * sign > 0.)
                    .unwrap_or((sign, now)),
            )
        } else {
            None
        };
        self.guidance = turn;
        let before = self.heading;
        self.advance(now, first, turn, cap);
        if turn.is_some() && arc(before, self.heading).abs() >= remaining.abs() {
            self.heading = wrapped_heading(goal);
            self.guidance = None;
            self.follow = arc(before, self.heading).abs() > 0.0001;
        }
    }

    /// Guidance that faces its goal at once.
    pub fn snap(&mut self, now: Instant, goal: f32) {
        self.guidance = None;
        self.observed = now;
        self.consumed = true;
        if goal.is_finite() {
            self.follow = arc(self.heading, goal).abs() > 0.0001;
            self.heading = wrapped_heading(goal);
        }
    }

    fn advance(&mut self, now: Instant, first: Duration, turn: Option<(f32, Instant)>, cap: f32) {
        self.follow = turn.is_some();
        if self.consumed && self.observed == now {
            return;
        }
        let seconds = if self.observed == now {
            first
        } else {
            now.saturating_duration_since(self.observed)
        }
        .min(eq_client_core::movement::FRAME_CAP)
        .as_secs_f32();
        self.observed = now;
        self.consumed = true;
        if let Some((sign, since)) = turn {
            let held =
                now.saturating_duration_since(since).as_secs_f32() + 1. / TURN_STEPS_PER_SECOND;
            self.heading =
                wrapped_heading(self.heading + sign * ramped_turn(held - seconds, held, cap));
        }
        // No step is consumed on the frame that observes release. Queued
        // samples may still report already-held time, but cannot add facing.
    }
}

impl super::TurnControls {
    /// Ordinary samples include any released turn in the starting heading.
    /// A ground frame starts from the facing it already integrated.
    pub(super) fn sampled_heading(
        &self,
        now: Instant,
        start: f32,
        sign: f32,
        span: f32,
        cap: f32,
    ) -> f32 {
        // The frame a key goes down already turns at the first step.
        let held = self.turn_held.map_or(0., |(_, since)| {
            now.saturating_duration_since(since).as_secs_f32() + 1. / TURN_STEPS_PER_SECOND
        });
        wrapped_heading(start + sign * ramped_turn(held - span, held, cap))
    }
}

pub(super) fn wrapped_heading(heading: f32) -> f32 {
    let wrapped = heading.rem_euclid(512.);
    // A negative angle less than half an ulp from north rounds to a full
    // turn in f32. Its canonical snapshot is zero.
    if wrapped >= 512. { 0. } else { wrapped }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ground_turn_across_north_keeps_the_first_ramped_step() {
        let now = Instant::now();
        let controls = crate::TurnControls {
            turn_held: Some((false, now)),
            ..Default::default()
        };
        let span = 1. / TURN_STEPS_PER_SECOND;
        let step = ramped_turn(0., span, 12.);
        let facing = controls.sampled_heading(now, step.next_down(), -1., span, 12.);
        assert_eq!(facing.to_bits(), 0_f32.to_bits());
        let facing = controls.sampled_heading(now, step + 1., -1., span, 12.);
        assert!((facing - 1.).abs() < 0.000_01);
    }

    #[test]
    fn a_released_turn_across_north_is_counted_without_an_active_key() {
        let controls = crate::TurnControls {
            released_turn: -0.25,
            ..Default::default()
        };
        let start = 0.25_f32.next_down() + controls.released_turn;
        let facing = controls.sampled_heading(Instant::now(), start, 0., 0.1, 12.);
        assert_eq!(facing.to_bits(), 0_f32.to_bits());
    }

    #[test]
    fn a_pursuit_turn_toward_north_never_reports_a_whole_turn() {
        // Adding the half turn in arc() can make the turn slightly larger
        // than the remaining angle. The tiny overshoot wraps back to north.
        let heading = crate::turn_toward(0.000_01, 0., 1.);
        assert!((0.0..512.0).contains(&heading), "heading {heading}");
        assert_eq!(heading.to_bits(), 0_f32.to_bits());
        assert_eq!(
            crate::turn_toward(0.25, 511., 0.5).to_bits(),
            511.75_f32.to_bits()
        );
        assert_eq!(
            crate::turn_toward(511.75, 1., 0.5).to_bits(),
            0.25_f32.to_bits()
        );
        assert!(crate::turn_toward(f32::NAN, 0., 1.).is_nan());
    }

    #[test]
    fn a_guided_turn_crossing_north_keeps_a_canonical_snapshot() {
        let start = Instant::now();
        let step = Duration::from_nanos(16_666_667);
        let mut ordinary = Facing::new(0., start, None);
        ordinary.observe(start, step, Some((1., start)), 12.);
        let mut facing = Facing::new(ordinary.heading.next_down(), start, None);
        facing.guide(start, step, 510., 12.);
        assert_eq!(facing.heading.to_bits(), 0f32.to_bits());
        facing.guide(start + step, step, 510., 12.);
        assert!((510.0..512.0).contains(&facing.heading));
    }

    #[test]
    fn guidance_corners_use_the_actual_keyboard_ramp_and_race_cap() {
        let step = Duration::from_nanos(16_666_667);
        for goal in [128., 256.] {
            for cap in [12., 8., 3.] {
                let start = Instant::now();
                let mut guided = Facing::new(0., start, None);
                let mut physical = Facing::new(0., start, None);
                let sign = arc(0., goal).signum();
                let mut arrived = false;
                for frame in 0..360 {
                    let now = start + step * frame;
                    let before = guided.heading;
                    let ordinary = physical.heading;
                    physical.observe(now, step, Some((sign, start)), cap);
                    guided.guide(now, step, goal, cap);
                    let actual = arc(before, guided.heading).abs();
                    let allowed = arc(ordinary, physical.heading).abs();
                    assert!(
                        actual <= allowed + 0.0001,
                        "goal={goal} cap={cap} frame={frame}"
                    );
                    if frame == 0 {
                        assert!((actual - 1. / 3.).abs() < 0.0001);
                    }
                    if arc(guided.heading, goal).abs() < 0.0001 {
                        arrived = true;
                        break;
                    }
                }
                assert!(arrived, "goal={goal} cap={cap}");
                let reached = guided.heading;
                guided.guide(start + step * 361, step, goal, cap);
                assert_eq!(guided.heading.to_bits(), reached.to_bits());
                assert!(!guided.follow);
            }
        }
    }

    #[test]
    fn guidance_reversal_release_and_duplicate_observation_do_not_replay_turns() {
        let start = Instant::now();
        let step = Duration::from_nanos(16_666_667);
        let mut facing = Facing::new(511.5, start, None);
        facing.guide(start, step, 128., 12.);
        let first = facing.heading;
        facing.guide(start, step, 128., 12.);
        assert_eq!(facing.heading.to_bits(), first.to_bits());
        for frame in 1..32 {
            facing.guide(start + step * frame, step, 128., 12.);
        }
        let before = facing.heading;
        facing.guide(start + step * 32, step, 0., 12.);
        assert!((arc(before, facing.heading) + 1. / 3.).abs() < 0.0001);
        let stopped = facing.heading;
        facing.observe(start + step * 33, step, None, 12.);
        assert_eq!(facing.heading.to_bits(), stopped.to_bits());
        facing.guide(start + step * 34, step, 128., 12.);
        assert!((arc(stopped, facing.heading) - 1. / 3.).abs() < 0.0001);
    }

    #[test]
    fn release_has_no_extra_frame_and_repress_restarts_the_ramp() {
        for sign in [-1., 1.] {
            let start = Instant::now();
            let step = Duration::from_nanos(16_666_667);
            let mut facing = Facing::new(511.5, start, None);
            for frame in 0..32 {
                facing.observe(start + step * frame, step, Some((sign, start)), 12.);
            }
            let held = facing.heading;
            assert!((arc(511.5, held) - sign * 106.).abs() < 0.000_2);
            for frame in 32..48 {
                facing.observe(start + step * frame, step, None, 12.);
                assert_eq!(facing.heading.to_bits(), held.to_bits());
                assert!(!facing.follow);
            }
            let pressed = start + step * 48;
            facing.observe(pressed, step, Some((sign, pressed)), 12.);
            assert!((arc(held, facing.heading) - sign / 3.).abs() < 0.000_1);
        }
    }
}
