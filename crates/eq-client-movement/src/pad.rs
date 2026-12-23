//! One actual pad probe, followed by its admission-bound movement result.
use super::{AirborneController, CollisionWorld, Controls};
use eq_client_core::{
    ClientCommand, LocalPadCompletion, LocalPadCrossing, PadArrivalStep, WorldPosition,
};
use eq_client_core::{ZoningCommand, stamp::Stamp};
use glam::Vec3;
use std::time::Instant;

/// A teleport pad crossing under way: the crossing, its one probe and how
/// far its request has come.
pub struct PendingPad {
    crossing: LocalPadCrossing,
    prepared: Option<Prepared>,
    submitted: bool,
    retried: bool,
    stopped: bool,
    notice: Option<String>,
}

struct Prepared {
    step: PadArrivalStep,
    position: WorldPosition,
    airborne: AirborneController,
    created: Instant,
}

impl Controls {
    /// Starts a pad crossing, ending any earlier one.
    pub fn begin_pad(&mut self, crossing: LocalPadCrossing) {
        self.local_pad_landed();
        self.pad = Some(PendingPad {
            crossing,
            prepared: None,
            submitted: false,
            retried: false,
            stopped: false,
            notice: None,
        });
    }

    /// Retain the single observation through a full outbox; do not probe a
    /// later floor or consume vertical momentum twice while retrying.
    pub fn prepare_pad(&mut self, collision: &CollisionWorld, stand_height: f32) {
        let Some(pad) = self
            .pad
            .as_mut()
            .filter(|pad| pad.prepared.is_none() && !pad.stopped)
        else {
            return;
        };
        let origin = Vec3::from_array(eq_client_core::render_position(pad.crossing.landing));
        let Some(arrival) = collision.pad_arrival(origin, stand_height) else {
            self.stop_pad("invalid arrival body or position");
            return;
        };
        let mut airborne = self.vertical.airborne.clone().unwrap_or_default();
        let step = PadArrivalStep {
            floor: arrival.floor(),
            stand_height,
            vertical_speed: airborne.velocity(),
        };
        let position = eq_client_core::world_position(
            arrival.first_step(&mut airborne).to_array(),
            pad.crossing.landing.heading,
        );
        pad.prepared = Some(Prepared {
            step,
            position,
            airborne,
            created: Instant::now(),
        });
    }

    pub(crate) fn submit_pad(
        &mut self,
        outbox: &dyn eq_client_core::outbox::Sender,
        world: &eq_client_core::world::ClientWorld,
    ) {
        let Some(pad) = self
            .pad
            .as_mut()
            .filter(|pad| !pad.submitted && !pad.stopped)
        else {
            return;
        };
        let Some(prepared) = pad.prepared.as_ref() else {
            return;
        };
        match outbox.try_post(world, |_| {
            ClientCommand::Zoning(
                Stamp {
                    session_id: pad.crossing.session_id,
                    created: prepared.created,
                }
                .on(ZoningCommand::FinishLocalPad {
                    revision: pad.crossing.revision,
                    step: prepared.step,
                }),
            )
        }) {
            Ok(()) => pad.submitted = true,
            Err(eq_client_core::outbox::Refusal::Busy) => (),
            Err(reason) => self.stop_pad(&reason.to_string()),
        }
    }

    /// Takes a refusal of the request for crossing `revision`: one retry of the
    /// same probe, then the crossing stops with the reason.
    pub fn pad_refused(&mut self, revision: u64, reason: &str) {
        let Some(pad) = self
            .pad
            .as_mut()
            .filter(|pad| pad.crossing.revision == revision && pad.submitted && !pad.stopped)
        else {
            return;
        };
        if pad.retried {
            self.stop_pad(reason);
        } else {
            // A refusal consumes no network revision. Retry the same observation
            // once; never sample a later floor or loop on invalid physics.
            pad.retried = true;
            pad.submitted = false;
        }
    }

    fn stop_pad(&mut self, reason: &str) {
        let Some(pad) = self.pad.as_mut() else {
            return;
        };
        pad.stopped = true;
        pad.notice = Some(format!(
            "Pad arrival could not finish: {reason}. Movement is paused. Use /quit, then log in and enter the world again."
        ));
        self.sample.refused = pad.notice.clone();
        self.choices.end_autorun();
        self.following = None;
    }

    /// A failed handshake leaves chat's existing /quit recovery available.
    /// It cannot release an unverified raw landing into ordinary movement.
    pub(crate) fn take_pad_notice(&mut self) -> Option<String> {
        self.pad.as_mut()?.notice.take()
    }

    /// Only the matching local movement result commits this trial physics.
    pub fn complete_pad(&mut self, completed: LocalPadCompletion) {
        let Some(pad) = self
            .pad
            .as_ref()
            .filter(|pad| pad.crossing == completed.crossing && pad.submitted && !pad.stopped)
        else {
            return;
        };
        let Some(prepared) = pad
            .prepared
            .as_ref()
            .filter(|prepared| prepared.position == completed.position)
        else {
            self.stop_pad("completion did not match the prepared arrival");
            return;
        };
        let mut airborne = prepared.airborne.clone();
        self.pad_landing = airborne.take_landing();
        // The next ordinary sample covers time after this actual first step.
        self.sample.last_accepted = prepared.created;
        self.vertical.airborne = self.vertical.airborne.as_ref().map(|_| airborne);
        if prepared
            .step
            .floor
            .is_some_and(|floor| floor > completed.crossing.landing.z - prepared.step.stand_height)
        {
            let (horizontal, _) = self.water.wet.units_per_second();
            self.water.wet = eq_client_core::movement::water::WetVelocity::from_units_per_second(
                horizontal, 0.0,
            );
        }
        self.pad = None;
        self.sample.refused = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn submitted_pad() -> (Controls, LocalPadCompletion) {
        let crossing = LocalPadCrossing {
            session_id: 11,
            spawn_id: 7,
            revision: 1,
            entry: WorldPosition::default(),
            landing: WorldPosition {
                z: 38.0,
                ..WorldPosition::default()
            },
        };
        let mut airborne = AirborneController::default();
        airborne.carry_from_water(-12.0, Vec3::ZERO, 70.0);
        let mut controls = Controls {
            vertical: super::super::VerticalControls {
                airborne: Some(airborne),
                ..Default::default()
            },
            ..Controls::default()
        };
        controls.begin_pad(crossing);
        let collision = CollisionWorld::new([
            [
                [-100.0, 38.0, -100.0],
                [100.0, 38.0, 100.0],
                [100.0, 38.0, -100.0],
            ],
            [
                [-100.0, 38.0, -100.0],
                [-100.0, 38.0, 100.0],
                [100.0, 38.0, 100.0],
            ],
        ])
        .unwrap();
        controls.prepare_pad(&collision, 3.75);
        let pad = controls.pad.as_mut().unwrap();
        pad.submitted = true;
        let completed = LocalPadCompletion {
            crossing,
            position: pad.prepared.as_ref().unwrap().position,
        };
        (controls, completed)
    }

    #[test]
    fn pad_completion_mismatch_stops_once_without_committing_trial_physics() {
        let (mut controls, completed) = submitted_pad();
        let accepted = controls.sample.last_accepted;
        controls.choices.autorun = true;
        let mut mismatch = completed;
        mismatch.position.z += 1.0;
        controls.complete_pad(mismatch);
        assert!(controls.pad.as_ref().unwrap().stopped);
        assert!(!controls.choices.autorun);
        assert_eq!(controls.sample.last_accepted, accepted);
        assert!(controls.pad_landing.is_none());
        assert!(
            (controls.vertical.airborne.as_ref().unwrap().velocity() + 12.0).abs() < f32::EPSILON
        );
        let notice = controls.take_pad_notice().unwrap();
        assert!(notice.contains("did not match") && notice.contains("Use /quit"));
        // A late matching result cannot reopen a terminal stop or repeat its line.
        controls.complete_pad(completed);
        controls.complete_pad(mismatch);
        assert!(controls.pad.as_ref().unwrap().stopped);
        assert!(controls.take_pad_notice().is_none());
        assert_eq!(controls.sample.refused.as_deref(), Some(notice.as_str()));
    }

    #[test]
    fn pad_retry_success_has_no_failure_notice() {
        let (mut controls, completed) = submitted_pad();
        controls.pad_refused(completed.crossing.revision, "retryable refusal");
        assert!(!controls.pad.as_ref().unwrap().submitted);
        assert!(controls.take_pad_notice().is_none());
        assert!(controls.sample.refused.is_none());
        controls.pad.as_mut().unwrap().submitted = true;
        controls.complete_pad(completed);
        assert!(controls.pad.is_none());
        assert!(controls.take_pad_notice().is_none());
        assert!(controls.sample.refused.is_none());
        assert!(controls.pad_landing.is_some());
    }

    #[test]
    fn stale_or_cancelled_pad_completion_is_silent() {
        let (mut controls, completed) = submitted_pad();
        let mut stale = completed;
        stale.crossing.revision += 1;
        stale.position.z += 1.0;
        controls.complete_pad(stale);
        assert!(!controls.pad.as_ref().unwrap().stopped);
        assert!(controls.take_pad_notice().is_none());
        controls.complete_pad(completed);
        controls.complete_pad(completed);
        assert!(controls.pad.is_none());
        assert!(controls.sample.refused.is_none());
        for reset in [false, true] {
            let (mut controls, completed) = submitted_pad();
            if reset {
                controls.reset(None);
            } else {
                controls.same_zone_landed();
            }
            controls.complete_pad(completed);
            assert!(controls.pad.is_none());
            assert!(controls.take_pad_notice().is_none());
            assert!(controls.sample.refused.is_none());
        }
    }

    #[test]
    fn current_refusal_retries_once_then_offers_reentry_without_releasing_raw_placement() {
        let mut controls = Controls::default();
        controls.begin_pad(LocalPadCrossing {
            session_id: 11,
            spawn_id: 7,
            revision: 1,
            entry: WorldPosition::default(),
            landing: WorldPosition::default(),
        });
        controls.choices.autorun = true;
        controls.pad.as_mut().unwrap().submitted = true;
        controls.pad_refused(2, "stale");
        assert!(controls.pad.as_ref().unwrap().submitted);
        controls.pad_refused(1, "invalid observation");
        assert!(!controls.pad.as_ref().unwrap().submitted);
        assert!(!controls.pad.as_ref().unwrap().stopped);
        assert!(controls.take_pad_notice().is_none());
        assert!(controls.sample.refused.is_none());
        controls.pad.as_mut().unwrap().submitted = true;
        controls.pad_refused(1, "invalid observation");
        assert!(controls.pad.as_ref().unwrap().stopped);
        assert!(!controls.choices.autorun);
        assert!(controls.take_pad_notice().unwrap().contains("Use /quit"));
        assert!(controls.take_pad_notice().is_none());
        controls.pad_refused(1, "duplicate");
        assert!(controls.take_pad_notice().is_none());
        controls.reset(None);
        assert!(controls.pad.is_none());
    }
}
