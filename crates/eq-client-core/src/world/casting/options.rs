//! Per-admission synchronization for independent casting and spellbook preferences.
use crate::{
    Capability, CastCommand, CastingOptions, SpellbookAction, SpellbookCommand, SpellbookOptions,
    world::ClientWorld,
};
use std::time::{Duration, Instant};

const REPLY_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone, Debug)]
struct Pending<T> {
    id: u64,
    options: T,
    submitted: Instant,
}

/// Queue admission never enables a policy. Only a matching worker reply does.
#[derive(Clone, Debug, Default)]
pub(super) struct Choices<T> {
    applied: T,
    wanted: T,
    pending: Option<Pending<T>>,
    result: Option<(u64, Result<T, String>)>,
    next_id: u64,
    retry_after: Option<Instant>,
    resync: bool,
}

impl<T: Copy + Default + Eq> Choices<T> {
    pub(super) fn effective(&self) -> T {
        if self.applied == self.wanted && !self.resync && self.pending.is_none() {
            self.applied
        } else {
            T::default()
        }
    }

    pub(super) const fn result(&self) -> Option<&(u64, Result<T, String>)> {
        self.result.as_ref()
    }

    /// Suspended admissions can resume with the worker's old choice. Reassert
    /// even an off preference, and never reuse a pending request's identity.
    pub(super) fn suspend(&mut self) {
        self.applied = T::default();
        self.pending = None;
        self.result = None;
        self.retry_after = None;
        self.resync = true;
    }

    fn request(&mut self, wanted: T, now: Instant) -> Option<u64> {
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
        Some(self.next_id)
    }

    fn submitted(&mut self, request_id: u64, options: T, now: Instant) {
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
        result: Result<T, String>,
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
                self.applied = T::default();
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

    /// Manual preparation must not sit the player during an ordinary cast.
    /// Unanswered casts and the stricter song rule for scribing stay independent.
    #[must_use]
    pub fn holds_spellbook(&self, action: SpellbookAction) -> bool {
        let casting = &self.casting;
        if casting.unanswered() {
            return true;
        }
        let ordinary = casting.casting_other_than_song();
        if !ordinary {
            return casting.cast.is_some() && action == SpellbookAction::Scribe;
        }
        let posture = self
            .player()
            .and_then(|player| self.posture(player.spawn_id));
        casting.choices.effective().holds_spellbook_courtesy(
            ordinary,
            action,
            posture,
            casting.book_choices.effective(),
        )
    }

    /// Send an explicit initial preference even when sitting is required.
    /// Merely preparing or queueing it cannot enable standing memorization.
    pub fn book_options_request(
        &mut self,
        memorize_without_sitting: bool,
        now: Instant,
    ) -> Option<SpellbookCommand> {
        if !self.connected || !self.can(Capability::GameplayDepartures) {
            return None;
        }
        let choices = &mut self.casting.book_choices;
        if choices.next_id == 0 {
            choices.resync = true;
        }
        let request_id = choices.request(
            SpellbookOptions {
                memorize_without_sitting,
            },
            now,
        )?;
        Some(SpellbookCommand::SetOptions {
            request_id,
            memorize_without_sitting,
        })
    }

    /// Remember a successfully queued preference until its worker answers.
    pub fn book_options_submitted(&mut self, command: &SpellbookCommand, now: Instant) {
        if let SpellbookCommand::SetOptions {
            request_id,
            memorize_without_sitting,
        } = command
        {
            self.casting.book_choices.submitted(
                *request_id,
                SpellbookOptions {
                    memorize_without_sitting: *memorize_without_sitting,
                },
                now,
            );
        }
    }

    /// Prepare the current preference for the local worker, without changing
    /// the acknowledged policy. No wire message or server permission is implied.
    pub fn casting_options_request(&mut self, enabled: bool, now: Instant) -> Option<CastCommand> {
        if !self.connected || !self.can(Capability::GameplayDepartures) {
            return None;
        }
        let request_id = self.casting.choices.request(
            CastingOptions {
                act_while_casting: enabled,
            },
            now,
        )?;
        Some(CastCommand::SetOptions {
            request_id,
            act_while_casting: enabled,
        })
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
