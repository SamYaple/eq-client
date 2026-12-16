//! One admission's acknowledged local casting policy and its queued choice.
use crate::{Capability, CastCommand, CastingOptions, world::ClientWorld};
use std::time::{Duration, Instant};

const REPLY_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone, Debug)]
struct Pending {
    id: u64,
    options: CastingOptions,
    submitted: Instant,
}

/// Queue admission never enables the policy: only a matching worker reply does.
#[derive(Clone, Debug, Default)]
pub(super) struct Choices {
    applied: CastingOptions,
    wanted: CastingOptions,
    pending: Option<Pending>,
    result: Option<(u64, Result<CastingOptions, String>)>,
    next_id: u64,
    retry_after: Option<Instant>,
    resync: bool,
}

impl Choices {
    pub(super) fn effective(&self) -> CastingOptions {
        CastingOptions {
            act_while_casting: self.applied.act_while_casting
                && self.wanted.act_while_casting
                && !self.resync
                && self.pending.is_none(),
        }
    }

    pub(super) const fn result(&self) -> Option<&(u64, Result<CastingOptions, String>)> {
        self.result.as_ref()
    }

    /// Suspended admissions can resume with the worker's old choice. Reassert
    /// even an off preference, and never reuse a pending request's identity.
    pub(super) fn suspend(&mut self) {
        self.applied = CastingOptions::default();
        self.pending = None;
        self.result = None;
        self.retry_after = None;
        self.resync = true;
    }

    fn request(&mut self, wanted: CastingOptions, now: Instant) -> Option<CastCommand> {
        if self.wanted != wanted {
            self.wanted = wanted;
            self.retry_after = None;
        }
        if self.pending.as_ref().is_some_and(|pending| {
            now.saturating_duration_since(pending.submitted) >= REPLY_TIMEOUT
        }) {
            // An unanswered command may have installed either choice. Hold
            // courtesy until a fresh absolute choice has been acknowledged.
            self.suspend();
        }
        if self.pending.is_some()
            || (!self.resync && self.applied == wanted)
            || self.retry_after.is_some_and(|due| now < due)
        {
            return None;
        }
        self.next_id = self.next_id.checked_add(1)?;
        Some(CastCommand::SetOptions {
            request_id: self.next_id,
            act_while_casting: wanted.act_while_casting,
        })
    }

    fn submitted(&mut self, request_id: u64, options: CastingOptions, now: Instant) {
        if request_id == self.next_id && self.pending.is_none() {
            self.pending = Some(Pending {
                id: request_id,
                options,
                submitted: now,
            });
        }
    }

    pub(super) fn answered(
        &mut self,
        request_id: u64,
        result: Result<CastingOptions, String>,
        now: Instant,
    ) -> bool {
        let Some(pending) = self
            .pending
            .as_ref()
            .filter(|pending| pending.id == request_id)
        else {
            return false;
        };
        match &result {
            Ok(options) if *options == pending.options => {
                self.applied = *options;
                self.resync = false;
                self.retry_after = None;
            }
            Ok(_) => {
                // Unexpected feedback cannot turn on frontend permission.
                self.applied = CastingOptions::default();
                self.resync = true;
                self.retry_after = Some(now + Duration::from_secs(1));
            }
            Err(_) => {
                // A refusal retains the previously acknowledged choice.
                self.retry_after = Some(now + Duration::from_secs(1));
            }
        }
        self.pending = None;
        self.result = Some((request_id, result));
        true
    }
}

impl ClientWorld {
    /// The input-origin rule, before Bind Wound becomes a common skill use.
    /// Hotbuttons never gain a casting or pending-cast hold. The unrelated
    /// ability-reply hotbar guard remains at its existing input boundary.
    #[must_use]
    pub fn bandage_input_refusal(
        &self,
        origin: crate::bind_wound::BandageInput,
        exempt: bool,
    ) -> Option<u32> {
        if !crate::generations::dialect(self.generation).bandage_input_rules {
            return None;
        }
        origin.cast_refusal(
            self.casting.choices.effective(),
            self.casting
                .cast
                .is_some_and(|(spell, ..)| (1..10000).contains(&spell)),
            exempt,
        )
    }

    /// Prepare the current preference for the local worker, without changing
    /// the acknowledged policy. No wire message or server permission is implied.
    pub fn casting_options_request(&mut self, enabled: bool, now: Instant) -> Option<CastCommand> {
        if !self.connected || !self.can(Capability::GameplayDepartures) {
            return None;
        }
        self.casting.choices.request(
            CastingOptions {
                act_while_casting: enabled,
            },
            now,
        )
    }

    /// Record successful queue admission of the exact proposed local setting.
    /// A later admitted reply must still match its request and choice.
    pub fn casting_options_submitted(&mut self, command: &CastCommand, now: Instant) {
        if let CastCommand::SetOptions {
            request_id,
            act_while_casting,
        } = command
        {
            self.casting.choices.submitted(
                *request_id,
                CastingOptions {
                    act_while_casting: *act_while_casting,
                },
                now,
            );
        }
    }
}
