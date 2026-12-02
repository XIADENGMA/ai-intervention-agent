use std::sync::Arc;

use indexmap::IndexMap;

use super::events::TaskCounts;
use super::loops::Ledger;
use super::status::TaskStatus;
use super::task::Task;

/// Everything that the queue's lock protects.
#[derive(Debug, Default)]
pub(super) struct State {
    /// In insertion order. Order decides which task becomes active next.
    pub(super) tasks: IndexMap<String, Arc<Task>>,
    pub(super) active_task_id: Option<String>,
    pub(super) ledger: Ledger,
}

impl State {
    /// Tasks that wait for an answer. Answered tasks stay for a few seconds so that the agent
    /// can fetch the answer, and they do not use up a place.
    pub(super) fn unanswered(&self) -> usize {
        self.tasks
            .values()
            .filter(|task| task.status != TaskStatus::Completed)
            .count()
    }

    pub(super) fn counts(&self, max_tasks: usize) -> TaskCounts {
        let mut counts = TaskCounts {
            total: self.tasks.len(),
            pending: 0,
            active: 0,
            completed: 0,
            max: max_tasks,
        };
        for task in self.tasks.values() {
            match task.status {
                TaskStatus::Pending => counts.pending += 1,
                TaskStatus::Active => counts.active += 1,
                TaskStatus::Completed => counts.completed += 1,
                TaskStatus::Removed => {}
            }
        }
        counts
    }
}
