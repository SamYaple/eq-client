//! Runtime option synchronization with the current admission's worker.
use bevy::prelude::*;
use eq_client_core::movement::MotionCommand;
use eq_client_core::settings::SettingCommand;
use eq_client_core::{
    Capability, ClientCommand, movement::MovementOptions, qol::Fix, world::ClientWorld,
};
use eq_client_core::{SpellbookCommand, stamp::Stamp};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

// The worker refuses a queued setting after one second. Leave time to hear
// that result before resubmitting an absolute policy on the same command queue.
const REPLY_TIMEOUT: Duration = Duration::from_secs(2);

/// Tracks local worker application separately from successful queue admission.
#[derive(Resource, Default)]
pub(crate) struct MovementSync {
    session: Option<u64>,
    wanted: Option<MovementOptions>,
    applied: Option<MovementOptions>,
    conservative: Option<MovementOptions>,
    pending: Option<Pending>,
    next_id: u64,
    retry_after: Option<Instant>,
    last_settlement: Option<Settlement>,
}

struct Pending {
    request_id: u64,
    options: MovementOptions,
    submitted: Instant,
}

struct Settlement {
    request_id: u64,
    observed: Instant,
    status: SettlementStatus,
}

enum SettlementStatus {
    Applied,
    WorkerRefused,
    UnexpectedPolicy,
    ReplyTimeout,
}

impl SettlementStatus {
    const fn as_str(&self) -> &'static str {
        match self {
            Self::Applied => "applied",
            Self::WorkerRefused => "worker_refused",
            Self::UnexpectedPolicy => "unexpected_policy",
            Self::ReplyTimeout => "reply_timeout",
        }
    }
}

impl MovementSync {
    fn common_policy(a: MovementOptions, b: MovementOptions) -> Option<MovementOptions> {
        a.same_permissions(b).then_some(MovementOptions {
            run_speed_multiplier: a.run_speed_multiplier.min(b.run_speed_multiplier),
            ..a
        })
    }

    /// A move after the pending option command can reach the worker before
    /// its reply reaches us. Use a pace valid under either worker policy.
    /// Permission changes still require confirmation before motion resumes.
    pub(crate) fn usable(
        &self,
        session: Option<u64>,
        wanted: MovementOptions,
    ) -> Option<MovementOptions> {
        if self.session != session {
            return None;
        }
        let policy = Self::common_policy(self.applied.or(self.conservative)?, wanted)?;
        match &self.pending {
            Some(pending) => Self::common_policy(policy, pending.options),
            None => Some(policy),
        }
    }

    /// Forgets the policy when a world reset can discard the pending reply.
    pub(crate) fn invalidate(&mut self) {
        // A resumed admission may still have the worker's previous choices.
        // Reestablish the actual policy even if the user wants the defaults.
        self.wanted = None;
        self.applied = None;
        self.conservative = None;
        self.pending = None;
        self.retry_after = None;
        self.last_settlement = None;
    }

    fn tell(
        &mut self,
        world: &ClientWorld,
        outbox: &crate::outbox::Outbox,
        wanted: MovementOptions,
        now: Instant,
    ) {
        let session = world.session_id();
        // Each worker starts at the defaults. A departure policy is fixed
        // for the admission, so a worker that withholds it stays at the
        // defaults even when a refused transfer resumes the same admission.
        if self.session != session
            || (self.applied.is_none() && !world.can(Capability::GameplayDepartures))
        {
            self.invalidate();
            self.session = session;
            self.applied = Some(MovementOptions::default());
        }
        if self.wanted != Some(wanted) {
            self.wanted = Some(wanted);
            self.retry_after = None;
        }
        self.settle(world, wanted, now);
        if self.pending.is_some()
            || self.applied == Some(wanted)
            || self.retry_after.is_some_and(|due| now < due)
        {
            return;
        }
        let Some(session_id) = session else { return };
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let request_id = self.next_id;
        if outbox.tell(
            world,
            ClientCommand::Motion(
                Stamp {
                    session_id,
                    created: now,
                }
                .on(MotionCommand::Options {
                    request_id,
                    options: wanted,
                }),
            ),
        ) {
            self.pending = Some(Pending {
                request_id,
                options: wanted,
                submitted: now,
            });
            self.retry_after = None;
        }
    }

    fn settle(&mut self, world: &ClientWorld, wanted: MovementOptions, now: Instant) {
        let Some(pending) = &self.pending else {
            return;
        };
        let status = if let Some((_, result)) = world
            .movement_options_result()
            .filter(|(id, _)| *id == pending.request_id)
        {
            match result {
                Ok(options) if *options == pending.options => {
                    self.applied = Some(*options);
                    self.conservative = None;
                    SettlementStatus::Applied
                }
                _ => {
                    if pending.options == wanted {
                        self.retry_after = Some(now + Duration::from_secs(1));
                    }
                    if result.is_ok() {
                        self.applied = None;
                        self.conservative = None;
                        SettlementStatus::UnexpectedPolicy
                    } else {
                        SettlementStatus::WorkerRefused
                    }
                }
            }
        } else if now.saturating_duration_since(pending.submitted) >= REPLY_TIMEOUT {
            // The worker may already be using the unanswered choice. Keep
            // only the pace known safe under every possible policy. A
            // permission difference has no common policy and holds motion.
            self.conservative = self
                .applied
                .or(self.conservative)
                .and_then(|previous| Self::common_policy(previous, pending.options));
            self.applied = None;
            SettlementStatus::ReplyTimeout
        } else {
            return;
        };
        self.last_settlement = Some(Settlement {
            request_id: pending.request_id,
            observed: now,
            status,
        });
        self.pending = None;
    }

    /// Bounded renderer observations. A settlement age measures when the
    /// renderer consumed a reply or expired a request, without guessing when
    /// the worker acted. Worker feedback is reported separately.
    pub(crate) fn report(
        &self,
        session: Option<u64>,
        wanted: MovementOptions,
        now: Instant,
    ) -> Value {
        let age_ms = |instant| now.saturating_duration_since(instant).as_millis();
        let usable = self.usable(session, wanted);
        json!({
            "admission_id": session,
            "sync_admission_id": self.session,
            "wanted": wanted,
            "applied": self.applied,
            "conservative": self.conservative,
            "usable": usable,
            "waiting_for_policy": session.is_some() && usable.is_none(),
            "pending": self.pending.as_ref().map(|pending| json!({
                "request_id": pending.request_id,
                "options": pending.options,
                "age_ms": age_ms(pending.submitted),
            })),
            "last_settlement": self.last_settlement.as_ref().map(|settlement| json!({
                "request_id": settlement.request_id,
                "status": settlement.status.as_str(),
                "age_ms": age_ms(settlement.observed),
            })),
            "retry_in_ms": self.retry_after.map(|due| due.saturating_duration_since(now).as_millis()),
        })
    }
}

#[derive(Default)]
pub(crate) struct Told {
    book: Option<(u64, bool)>,
    polls: Option<(u64, bool)>,
}

pub(crate) fn tell(
    state: Res<super::OptionsState>,
    mut online: ResMut<crate::online::OnlineState>,
    outbox: ResMut<crate::outbox::Outbox>,
    mut movement_sync: ResMut<MovementSync>,
    mut told: Local<Told>,
    real: crate::real_clock::RealClock,
) {
    let world = online.world();
    let Some(session_id) = world.session_id().filter(|_| world.connected()) else {
        movement_sync.invalidate();
        *told = Told::default();
        return;
    };
    // Where the session offers no departures the official movement is wanted,
    // which every admission starts with, so nothing is sent and input is
    // never held waiting for a choice the server type refuses.
    let movement = eq_client_core::movement::offered_options(&state.options.qol, world);
    movement_sync.tell(world, &outbox, movement, real.now());
    let memorize_without_sitting = state.options.qol.on(Fix::MemorizeWhileStanding);
    if world.can(Capability::GameplayDepartures)
        && told.book != Some((session_id, memorize_without_sitting))
        && outbox.tell(
            world,
            ClientCommand::Spellbook(Stamp::now(session_id).on(SpellbookCommand::SetOptions {
                memorize_without_sitting,
            })),
        )
    {
        told.book = Some((session_id, memorize_without_sitting));
    }
    let enabled = state.options.qol.on(Fix::AnswerListPolls);
    if world.can(Capability::AnsweringListPolls)
        && told.polls != Some((session_id, enabled))
        && outbox.tell(
            world,
            ClientCommand::Setting(
                Stamp::now(session_id).on(SettingCommand::ListPolls { enabled }),
            ),
        )
    {
        told.polls = Some((session_id, enabled));
    }
    let now = real.now();
    if let Some(command) =
        online.casting_options_request(state.options.qol.on(Fix::ActWhileCasting), now)
    {
        let submitted = outbox.tell(
            online.world(),
            ClientCommand::Casting(
                Stamp {
                    session_id,
                    created: now,
                }
                .on(command.clone()),
            ),
        );
        if submitted {
            online.casting_options_submitted(&command, now);
        }
    }
}

#[cfg(test)]
mod tests;
