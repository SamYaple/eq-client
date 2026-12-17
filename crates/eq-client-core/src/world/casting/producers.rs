//! Exact successful local non-gem intents awaiting their SDK settlement.
use crate::{CastProducerKey, locks::lock};
use std::sync::Mutex;

#[derive(Clone, Debug, Default)]
struct State {
    next_id: u64,
    waiting: Vec<CastProducerKey>,
}

/// Interior access lets the common sender record acceptance synchronously.
/// Cloning a world copies this state rather than sharing a snapshot's waits.
#[derive(Debug, Default)]
pub(super) struct Producers(Mutex<State>);

impl Clone for Producers {
    fn clone(&self) -> Self {
        Self(Mutex::new(lock(&self.0).clone()))
    }
}

impl Producers {
    pub(super) fn reserve(&self) -> Option<u64> {
        let mut state = lock(&self.0);
        state.next_id = state.next_id.checked_add(1)?;
        Some(state.next_id)
    }

    pub(super) fn queued(&self, key: CastProducerKey) -> bool {
        let mut state = lock(&self.0);
        if state.waiting.contains(&key) {
            return false;
        }
        state.waiting.push(key);
        true
    }

    pub(super) fn settled(&self, key: CastProducerKey) -> bool {
        let mut state = lock(&self.0);
        let Some(index) = state.waiting.iter().position(|&waiting| waiting == key) else {
            return false;
        };
        state.waiting.remove(index);
        true
    }

    pub(super) fn held(&self) -> bool {
        !lock(&self.0).waiting.is_empty()
    }

    pub(super) fn clear(&self) {
        lock(&self.0).waiting.clear();
    }
}
