//! The tasks an NPC offers the player, as the session tells them (checklist
//! 6.560). An offer stands until the player answers it, the next offer
//! replaces it, or the admission ends.
//!
//! The task's words (titles, descriptions, step text) are the server's, and
//! only a window shows them: nothing here logs them.

pub use eq_network_game::tasks::{
    TaskAnswer, TaskCommand, TaskKind,
    offers::{OfferedStep, OfferedTask, TaskOffers},
};

/// The tasks an NPC offers, until the player answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskOffer {
    /// The admission it was heard in.
    pub session_id: u64,
    /// Which of the admission's offers this is, so that two alike still
    /// differ. An answer carries it back, and the session refuses one meant
    /// for an earlier offer.
    pub generation: u64,
    /// The offer, as sent.
    pub offers: TaskOffers,
}

impl TaskOffer {
    /// The offered task with this number.
    #[must_use]
    pub fn task(&self, task_id: u32) -> Option<&OfferedTask> {
        self.offers
            .tasks
            .iter()
            .find(|task| task.task_id == task_id)
    }
}
