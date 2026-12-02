//! The task queue: model, state machine, deadlines, loops, persistence.
//!
//! `TaskQueue` holds the questions that the AI agent asks. The Web UI routes and the MCP side
//! call it, and a subscriber to its event channel turns state changes into SSE messages.

pub mod answer;
mod cleanup;
mod events;
mod loops;
mod persist;
pub mod pydatetime;
mod pyvalue;
mod queue;
mod restore;
pub mod schemas;
mod state;
mod status;
mod task;

pub use cleanup::{
    CLEANUP_AGE_SECONDS, CLEANUP_PERIOD, CleanupHandle, HOTPATH_CLEANUP_THROTTLE_SECONDS,
};
pub use events::{TaskCounts, TaskEvent};
pub use loops::{LiveLoopTask, LoopSnapshot};
pub use persist::{DEFAULT_MAX_TASKS, snapshot_path};
pub use queue::{
    AddTaskError, CompleteError, DeadlineFailure, DeadlineState, NewTask, SetActiveError,
    TaskNotFound, TaskQueue,
};
pub use status::TaskStatus;
pub use task::{DeadlineError, ExtendLimits, Task, TaskResult};
