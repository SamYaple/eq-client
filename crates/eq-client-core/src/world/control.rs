//! The player's own control as the world keeps it: the session's
//! interpreted stun, and the posture owner's unconsciousness with the HP
//! basis it accepted. [`Control`] owns both.
use super::{Changes, Ignored, Notice};
use crate::control::{HitPointBasis, StunState};

/// The posture owner's interpreted control and its optional accepted HP
/// basis. A new server report invalidates the basis without waking anyone.
#[derive(Clone, Copy, Debug)]
struct Consciousness {
    revision: u64,
    unconscious: bool,
    basis: Option<HitPointBasis>,
}

/// What the world keeps of the player's own control in an admission.
#[derive(Default)]
pub(super) struct Control {
    /// The session's interpreted stun state and latest revision; None is
    /// unknown/unconfigured, not proof of clear control.
    stun: Option<(u64, StunState)>,
    /// The posture owner's accepted HP basis and admission-scoped control.
    unconscious: Option<Consciousness>,
}

impl Control {
    /// The interpreted stun state; None is unknown/unconfigured.
    pub(super) const fn stun_state(&self) -> Option<StunState> {
        match self.stun {
            Some((_, state)) => Some(state),
            None => None,
        }
    }

    /// The latest stun transition's revision, including expiry.
    pub(super) const fn stun_revision(&self) -> Option<u64> {
        match self.stun {
            Some((revision, _)) => Some(revision),
            None => None,
        }
    }

    /// Whether the posture owner's last accepted word was unconscious.
    pub(super) fn unconscious(&self) -> bool {
        self.unconscious.is_some_and(|control| control.unconscious)
    }

    /// The posture owner's last accepted HP basis.
    pub(super) fn accepted_basis(&self) -> Option<HitPointBasis> {
        self.unconscious.and_then(|control| control.basis)
    }

    /// A new server report invalidates the basis without waking anyone.
    pub(super) const fn withdraw_basis(&mut self) {
        if let Some(control) = &mut self.unconscious {
            control.basis = None;
        }
    }

    /// The admission ended, and its control with it.
    pub(super) fn forget(&mut self) {
        *self = Self::default();
    }

    /// The existing posture owner decides the transition, from a received
    /// HP report and counted equipment: its word is taken when its basis
    /// agrees with it and no newer word, or other word of the same
    /// revision, came before.
    pub(super) fn project_unconscious(
        &mut self,
        revision: u64,
        unconscious: bool,
        basis: HitPointBasis,
        news: &mut Changes,
    ) {
        if basis
            .current()
            .is_none_or(|current| (current < 1) != unconscious)
            || self.unconscious.is_some_and(|control| {
                revision < control.revision
                    || revision == control.revision && control.unconscious != unconscious
            })
        {
            news.ignore(Ignored::ByDesign);
            return;
        }
        let previous = self.unconscious();
        self.unconscious = Some(Consciousness {
            revision,
            unconscious,
            basis: Some(basis),
        });
        if previous != unconscious {
            news.notices.push(Notice::ServerString {
                id: if unconscious { 12877 } else { 12876 },
                arguments: Vec::new(),
                message_type: Some(if unconscious { 15 } else { 13 }),
            });
        }
    }

    /// Project the session owner's interpreted state. The raw opcode is
    /// deliberately not a second client-side timer or control authority.
    pub(super) fn project_stun(&mut self, revision: u64, state: StunState, news: &mut Changes) {
        if self.stun.is_some_and(|(current, _)| revision <= current) {
            news.ignore(Ignored::ByDesign);
            return;
        }
        let previous = self.stun_state();
        self.stun = Some((revision, state));
        if previous != Some(state) && (previous.is_some() || state == StunState::Stunned) {
            news.notices.push(Notice::Stun(state));
        }
    }
}
