use serde::Serialize;
use serde_json::{Value, json};

use super::status::TaskStatus;

/// Task counts by state, as `get_task_count` returns them and as the `stats` field of a
/// `task_changed` event carries them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct TaskCounts {
    pub total: usize,
    pub pending: usize,
    pub active: usize,
    pub completed: usize,
    /// The queue's `max_tasks`, which only unanswered tasks count against.
    pub max: usize,
}

/// One state change of one task. This is the `task_changed` event of `sse_event_schemas.py`.
///
/// Python calls each registered callback with `(task_id, old_status, new_status)`. The route
/// layer then reads the counts and builds the payload. Here the queue reads the counts under
/// its lock, once per operation, so every event of one operation carries the counts after it.
/// `old_status` is `None` for a new task. Equal `old_status` and `new_status` mean that only
/// the countdown changed (extend, freeze, a new default timeout).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskEvent {
    pub task_id: String,
    pub old_status: Option<TaskStatus>,
    pub new_status: TaskStatus,
    pub stats: TaskCounts,
}

impl TaskEvent {
    /// The SSE payload, with the keys in the order that the Python route writes them.
    pub fn payload(&self) -> Value {
        json!({
            "task_id": self.task_id,
            "old_status": self.old_status,
            "new_status": self.new_status,
            "stats": self.stats,
        })
    }
}
