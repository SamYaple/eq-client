//! The tasks an NPC offers the player and the journal of those they hold and
//! have finished, as the session tells them (checklist 6.560, 6.567). An
//! offer stands until the player answers it, the next offer replaces it, or
//! the admission ends.
//!
//! The task's words (titles, descriptions, step text) are the server's, and
//! only a window shows them: nothing here logs them.

pub use eq_network_game::tasks::{
    CompletedTask, Objective, Outcome, Rewards, Step, TaskActivity, TaskAnswer, TaskCommand,
    TaskCompletion, TaskDescription, TaskKind, TaskSlot,
    offers::{DoneStep, OfferedStep, OfferedTask, TaskHistory, TaskOffers},
};

use std::collections::BTreeMap;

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

/// One journal entry: its description and its steps by number.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskEntry {
    /// Which of the admission's entries this is. A cancel carries it back,
    /// and the session refuses one meant for an entry that is gone.
    pub generation: u64,
    /// The entry's description, as the server last sent it.
    pub description: TaskDescription,
    /// Its steps, by their number in the task.
    pub steps: BTreeMap<u32, TaskActivity>,
}

impl TaskEntry {
    /// The seconds left at this time (since 1970), or None for a task
    /// without a limit.
    #[must_use]
    pub fn seconds_left(&self, now: u64) -> Option<u64> {
        let TaskDescription {
            started_at,
            duration_seconds,
            ..
        } = self.description;
        (duration_seconds != 0)
            .then(|| (u64::from(started_at) + u64::from(duration_seconds)).saturating_sub(now))
    }
}

/// The journal of one admission: the tasks and quests held, the finished
/// ones, and the finished steps the server was asked for. `EQEmu` sends
/// every entry again on each zone's entry, so a new admission starts it
/// empty.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TaskJournal {
    entries: Vec<TaskEntry>,
    completed: Vec<CompletedTask>,
    /// How many finished lists came.
    listed: u64,
    histories: BTreeMap<u32, TaskHistory>,
    open_asked: u64,
}

impl TaskJournal {
    /// The entries, the task first and then the quests by slot.
    #[must_use]
    pub fn entries(&self) -> &[TaskEntry] {
        &self.entries
    }

    /// The entry with this generation.
    #[must_use]
    pub fn entry(&self, generation: u64) -> Option<&TaskEntry> {
        self.entries
            .iter()
            .find(|entry| entry.generation == generation)
    }

    /// The finished tasks the server last listed, in its order.
    #[must_use]
    pub fn completed(&self) -> &[CompletedTask] {
        &self.completed
    }

    /// Which of the admission's finished lists that is.
    #[must_use]
    pub const fn listed(&self) -> u64 {
        self.listed
    }

    /// A finished task's done steps, by its index in that list, once asked
    /// for and answered.
    #[must_use]
    pub fn history(&self, index: u32) -> Option<&TaskHistory> {
        self.histories.get(&index)
    }

    /// How many times the server asked for the journal to open in this
    /// admission.
    #[must_use]
    pub const fn open_asked(&self) -> u64 {
        self.open_asked
    }

    /// Takes an entry's description. The steps of an entry that was gone, or
    /// of another task in its slot, go with it.
    pub(crate) fn describe(&mut self, generation: u64, description: &TaskDescription) {
        self.open_asked += u64::from(description.open_journal);
        let place = |at: TaskSlot| (at.kind == TaskKind::Quest, at.slot);
        let index = self
            .entries
            .partition_point(|entry| place(entry.description.at) < place(description.at));
        let entry = TaskEntry {
            generation,
            description: description.clone(),
            steps: BTreeMap::new(),
        };
        match self.entries.get_mut(index) {
            Some(held) if held.generation == generation => {
                held.description = description.clone();
            }
            Some(held) if held.description.at == description.at => *held = entry,
            _ => self.entries.insert(index, entry),
        }
    }

    /// Takes a step of an entry the journal holds.
    pub(crate) fn step(&mut self, activity: &TaskActivity) {
        if let Some(entry) = self.held(activity.at, activity.task_id) {
            entry.steps.insert(activity.activity_id, activity.clone());
        }
    }

    /// The entry of this task in this slot.
    fn held(&mut self, at: TaskSlot, task_id: u32) -> Option<&mut TaskEntry> {
        self.entries
            .iter_mut()
            .find(|entry| entry.description.at == at && entry.description.task_id == task_id)
    }

    /// The title of the entry a step's or a task's end names; the program
    /// says nothing for one it doesn't hold.
    pub(crate) fn ended(&mut self, completion: &TaskCompletion) -> Option<String> {
        self.held(completion.at, completion.task_id)
            .map(|entry| entry.description.title.clone())
    }

    /// Empties a slot.
    pub(crate) fn remove(&mut self, at: TaskSlot) {
        self.entries.retain(|entry| entry.description.at != at);
    }

    /// Takes the finished list. A finished task's steps are asked for by its
    /// place in this list, so those of the last list go.
    pub(crate) fn finish(&mut self, list: &[CompletedTask]) {
        self.histories.clear();
        self.listed += 1;
        self.completed = list.to_vec();
    }

    /// Takes the steps of a finished task on the list.
    pub(crate) fn remember(&mut self, history: &TaskHistory) {
        if usize::try_from(history.index).is_ok_and(|index| index < self.completed.len()) {
            self.histories.insert(history.index, history.clone());
        }
    }
}
