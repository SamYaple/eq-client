//! How the requests stand that the session waits for an answer to.
//!
//! The session gives each kind a limited time and says when it passed, so
//! nothing here keeps a clock of its own. What the world holds for such a
//! request ends no later than the session's wait does.
use super::ClientWorld;
use eq_network_game::waits::{RequestWait, WaitState, WaitedRequest};
use std::collections::BTreeMap;

/// The session's word on each kind of request that is not settled.
#[derive(Default)]
pub(super) struct Waits(BTreeMap<WaitedRequest, WaitState>);

impl Waits {
    /// Forgets the admission's requests.
    pub(super) fn forget(&mut self) {
        self.0.clear();
    }
}

/// A world container the player asked to open.
#[derive(Clone, Copy, Debug)]
pub(super) struct AskedContainer {
    drop_id: u32,
    stage: Asked,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Asked {
    /// The session has not said yet that it waits. What it says of an
    /// earlier request does not end this one.
    New,
    Waiting,
    /// The session waits no more. It would still open the container, at
    /// whatever time the server does.
    Late,
}

impl AskedContainer {
    pub(super) const fn new(drop_id: u32) -> Self {
        Self {
            drop_id,
            stage: Asked::New,
        }
    }
}

impl ClientWorld {
    /// How the requests of this kind stand.
    #[must_use]
    pub fn wait(&self, request: WaitedRequest) -> WaitState {
        self.waits.0.get(&request).copied().unwrap_or_default()
    }

    /// Every kind of request that waits for an answer or is late.
    pub fn waits(&self) -> impl Iterator<Item = (WaitedRequest, WaitState)> + '_ {
        self.waits
            .0
            .iter()
            .map(|(request, state)| (*request, *state))
    }

    /// The world container whose opening request awaits an answer. One left
    /// unanswered too long holds nothing, though a late answer opens it.
    #[must_use]
    pub fn pending_container_open(&self) -> Option<u32> {
        let asked = self.zone.asked_container?;
        (asked.stage != Asked::Late).then_some(asked.drop_id)
    }

    /// Whether the server's answer may still open this world container.
    pub(super) fn asked_container(&self, drop_id: u32) -> bool {
        let asked = self.zone.asked_container;
        asked.is_some_and(|asked| asked.drop_id == drop_id)
    }

    /// The session refused to open this world container, or let go of it.
    /// It says so of an unanswered one too, which may yet open.
    pub(super) fn container_refused(&mut self, drop_id: u32) {
        let refused =
            |asked: &mut AskedContainer| asked.drop_id == drop_id && asked.stage != Asked::Late;
        self.zone.asked_container.take_if(refused);
    }

    pub(super) fn wait_news(&mut self, wait: RequestWait) {
        let RequestWait { request, state } = wait;
        if state == WaitState::Settled {
            self.waits.0.remove(&request);
        } else {
            self.waits.0.insert(request, state);
        }
        match (request, state) {
            (WaitedRequest::StationOpening, _) => {
                let asked = &mut self.zone.asked_container;
                match (asked.as_mut().map(|asked| &mut asked.stage), state) {
                    (Some(stage @ Asked::New), WaitState::Waiting) => *stage = Asked::Waiting,
                    (Some(stage @ Asked::Waiting), WaitState::Late) => *stage = Asked::Late,
                    // Answered, and the answer came before this word.
                    (Some(Asked::Waiting), WaitState::Settled) => *asked = None,
                    _ => (),
                }
            }
            (WaitedRequest::Combine, WaitState::Late | WaitState::Settled) => {
                self.combining = None;
            }
            _ => (),
        }
    }
}

#[cfg(test)]
mod tests;
