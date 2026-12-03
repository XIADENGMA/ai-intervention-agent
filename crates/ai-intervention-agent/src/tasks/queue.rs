use std::fs;
use std::io;
use std::num::NonZeroU16;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::Duration;

use aiia_types::PromptImage;
use thiserror::Error;
use tokio::sync::broadcast;
use tracing::{debug, info, warn};

use super::cleanup::{self, CleanupHandle};
use super::events::{TaskCounts, TaskEvent};
use super::loops::{CarriedText, LoopSnapshot};
use super::persist;
use super::pydatetime::PyDateTime;
use super::restore;
use super::state::State;
use super::status::TaskStatus;
use super::task::{DeadlineError, ExtendLimits, Task, TaskResult, normalize_optional_text};
use crate::clock::Clock;
use crate::constants::{
    AUTO_RESUBMIT_TIMEOUT_DEFAULT, AUTO_RESUBMIT_TIMEOUT_MAX, AUTO_RESUBMIT_TIMEOUT_MIN,
    HEADER_LABEL_MAX_LENGTH, LOOP_ID_MAX_LENGTH, LOOP_LABEL_MAX_LENGTH, LOOP_TEXT_MAX_LENGTH,
    PLACEHOLDER_MAX_LENGTH,
};

/// A prompt above this many UTF-8 bytes is accepted with a warning.
const PROMPT_WARN_BYTES: usize = 6 * 1024 * 1024;
/// A prompt above this many UTF-8 bytes is refused. It would weigh on the process memory, the
/// SSE history and the IPC payloads.
const PROMPT_REJECT_BYTES: usize = 10 * 1024 * 1024;

/// How many events a slow subscriber may fall behind before it loses some. It then gets
/// `RecvError::Lagged` and should re-read the task list, which every event asks for anyway.
const EVENT_BUFFER: usize = 1024;

/// The input of [`TaskQueue::add_task`]: the arguments of Python's `add_task`.
#[derive(Debug, Clone)]
pub struct NewTask {
    pub task_id: String,
    pub prompt: String,
    pub predefined_options: Option<Vec<String>>,
    pub predefined_options_defaults: Option<Vec<bool>>,
    /// Seconds. Zero or less turns the countdown off. Any other value is held between the
    /// constants `AUTO_RESUBMIT_TIMEOUT_MIN` and `AUTO_RESUBMIT_TIMEOUT_MAX`.
    pub auto_resubmit_timeout: i64,
    pub auto_resubmit_timeout_explicit: bool,
    pub feedback_placeholder: Option<String>,
    pub header_label: Option<String>,
    pub loop_id: Option<String>,
    pub loop_objective: Option<String>,
    pub loop_phase: Option<String>,
    pub success_criteria: Option<String>,
    pub iteration_label: Option<String>,
    pub prompt_images: Vec<Option<PromptImage>>,
}

impl NewTask {
    /// A task with the defaults of Python's `add_task`: no options, the default countdown.
    pub fn new(task_id: impl Into<String>, prompt: impl Into<String>) -> Self {
        Self {
            task_id: task_id.into(),
            prompt: prompt.into(),
            predefined_options: None,
            predefined_options_defaults: None,
            auto_resubmit_timeout: AUTO_RESUBMIT_TIMEOUT_DEFAULT,
            auto_resubmit_timeout_explicit: false,
            feedback_placeholder: None,
            header_label: None,
            loop_id: None,
            loop_objective: None,
            loop_phase: None,
            success_criteria: None,
            iteration_label: None,
            prompt_images: Vec::new(),
        }
    }
}

/// Why `add_task` refused a task. Python answers `False` for all three.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum AddTaskError {
    #[error("prompt of {bytes} bytes is over the limit of {PROMPT_REJECT_BYTES} bytes")]
    PromptTooLarge { bytes: usize },
    #[error("the queue is full ({max_tasks} unanswered tasks)")]
    QueueFull { max_tasks: usize },
    #[error("a task with this id exists, answered or not")]
    DuplicateTaskId,
}

/// Why `set_active_task` refused. Python answers `False` for both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum SetActiveError {
    #[error("task not found")]
    NotFound,
    #[error("task already completed")]
    Completed,
}

/// Why `complete_task` did not take an answer. Python answers `False` for both. An answered
/// task is final: the first answer wins and a second one changes nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum CompleteError {
    #[error("task not found")]
    NotFound,
    #[error("task already has an answer")]
    AlreadyAnswered,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("task not found")]
pub struct TaskNotFound;

/// The countdown numbers of a task after an extend or a freeze.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeadlineState {
    /// Manual extends only.
    pub extends_used: u32,
    pub auto_resubmit_timeout: i64,
}

/// A refused extend or freeze, with the numbers the route needs for its error body. For an
/// unknown task both are zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("{error}")]
pub struct DeadlineFailure {
    pub error: DeadlineError,
    pub state: DeadlineState,
}

/// The queue of questions that the AI agent asked, shared by the Web UI and the MCP side.
///
/// It is `Send + Sync`, so an `Arc<TaskQueue>` goes into the application state. No method
/// waits on anything but a short lock, and none is `async`. A method that changes a task also
/// writes the snapshot file before it returns, which can take a few milliseconds. A handler
/// that must not block can call it through `tokio::task::spawn_blocking`.
///
/// State changes are announced on a broadcast channel, see [`TaskQueue::subscribe`]. That
/// replaces the callbacks of the Python class.
pub struct TaskQueue {
    max_tasks: usize,
    clock: Arc<dyn Clock>,
    state: RwLock<State>,
    persist_path: Option<PathBuf>,
    /// One writer at a time, and the snapshot is taken after the lock is held. A slow disk then
    /// cannot let an old snapshot overwrite a newer file.
    persist_lock: Mutex<()>,
    events: broadcast::Sender<TaskEvent>,
    last_hotpath_cleanup: Mutex<f64>,
}

impl TaskQueue {
    /// Creates the queue. With a `persist_path`, the unfinished tasks of an earlier run are
    /// restored from that file and every change is written back to it.
    ///
    /// When the directory of the path cannot be created or written to, the queue works in
    /// memory only and logs a warning.
    pub fn new(max_tasks: usize, persist_path: Option<PathBuf>, clock: Arc<dyn Clock>) -> Self {
        let mut state = State::default();
        let persist_path = persist_path
            .filter(|path| !path.as_os_str().is_empty())
            .and_then(|path| match prepare_directory(&path) {
                Ok(()) => {
                    restore::restore(&mut state, &path, clock.as_ref());
                    Some(path)
                }
                Err(error) => {
                    warn!("task persistence is off, tasks stay in memory only: {error}");
                    None
                }
            });
        let (events, _) = broadcast::channel(EVENT_BUFFER);
        info!(
            max_tasks,
            persistence = ?persist_path,
            "task queue ready"
        );
        Self {
            max_tasks,
            clock,
            state: RwLock::new(state),
            persist_path,
            persist_lock: Mutex::new(()),
            events,
            last_hotpath_cleanup: Mutex::new(f64::NEG_INFINITY),
        }
    }

    /// Creates a queue that keeps its snapshot in `data_dir`, in the file that
    /// [`snapshot_path`](persist::snapshot_path) names for `port`. The application state builds
    /// the Web UI queue this way.
    pub fn in_data_dir(
        max_tasks: usize,
        data_dir: &Path,
        port: Option<NonZeroU16>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self::new(
            max_tasks,
            Some(persist::snapshot_path(data_dir, port)),
            clock,
        )
    }

    pub fn max_tasks(&self) -> usize {
        self.max_tasks
    }

    /// The snapshot file in use, or `None` when persistence is off.
    pub fn persist_path(&self) -> Option<&Path> {
        self.persist_path.as_deref()
    }

    /// A receiver of the `task_changed` events. It sees the events sent after this call.
    pub fn subscribe(&self) -> broadcast::Receiver<TaskEvent> {
        self.events.subscribe()
    }

    /// Empties the queue and the loop ledger. Returns how many tasks were dropped. No events.
    pub fn clear_all_tasks(&self) -> usize {
        let (count, had_loop_history) = {
            let mut state = self.write();
            let count = state.tasks.len();
            let had_loop_history = !state.ledger.is_empty();
            state.tasks.clear();
            state.ledger.clear();
            state.active_task_id = None;
            (count, had_loop_history)
        };
        if count > 0 {
            info!("cleared all {count} leftover tasks");
        }
        if count > 0 || had_loop_history {
            self.persist();
        }
        count
    }

    /// Adds a task. The first task of an empty queue becomes active, any other waits as
    /// pending. A task whose id is taken, also by an answered task not yet cleaned up, is
    /// refused, and so is one that arrives when `max_tasks` unanswered tasks are waiting.
    pub fn add_task(&self, new: NewTask) -> Result<(), AddTaskError> {
        // A character takes at most four bytes, so a short prompt cannot reach a limit, and
        // for the rest the byte length is what the limits mean.
        let prompt_bytes = new.prompt.len();
        if prompt_bytes > PROMPT_REJECT_BYTES {
            warn!(
                task_id = %new.task_id,
                "add_task refused: the prompt of {prompt_bytes} bytes is over the hard limit"
            );
            return Err(AddTaskError::PromptTooLarge {
                bytes: prompt_bytes,
            });
        }
        if prompt_bytes > PROMPT_WARN_BYTES {
            warn!(
                task_id = %new.task_id,
                "add_task got a very large prompt of {prompt_bytes} bytes, over the warning size, not refused"
            );
        }

        let events = {
            let mut state = self.write();
            let auto_resubmit_timeout = clamp_timeout(new.auto_resubmit_timeout);

            let unanswered = state.unanswered();
            if unanswered >= self.max_tasks {
                warn!(
                    "the queue is full ({}), cannot add task {}",
                    self.max_tasks, new.task_id
                );
                return Err(AddTaskError::QueueFull {
                    max_tasks: self.max_tasks,
                });
            }
            if state.tasks.contains_key(&new.task_id) {
                warn!("task id exists: {}", new.task_id);
                return Err(AddTaskError::DuplicateTaskId);
            }

            let loop_id = normalize_optional_text(new.loop_id.as_deref(), LOOP_ID_MAX_LENGTH);
            let mut loop_objective =
                normalize_optional_text(new.loop_objective.as_deref(), LOOP_TEXT_MAX_LENGTH);
            let mut success_criteria =
                normalize_optional_text(new.success_criteria.as_deref(), LOOP_TEXT_MAX_LENGTH);
            if let Some(loop_id) = &loop_id {
                if loop_objective.is_none() {
                    loop_objective =
                        state
                            .ledger
                            .carried_text(&state.tasks, loop_id, CarriedText::Objective);
                }
                if success_criteria.is_none() {
                    success_criteria = state.ledger.carried_text(
                        &state.tasks,
                        loop_id,
                        CarriedText::SuccessCriteria,
                    );
                }
            }

            let status = if state.active_task_id.is_none() {
                state.active_task_id = Some(new.task_id.clone());
                TaskStatus::Active
            } else {
                TaskStatus::Pending
            };
            let task = Task {
                task_id: new.task_id.clone(),
                prompt: new.prompt,
                predefined_options: new.predefined_options,
                predefined_options_defaults: new.predefined_options_defaults,
                auto_resubmit_timeout,
                auto_resubmit_timeout_explicit: new.auto_resubmit_timeout_explicit,
                created_at: PyDateTime::now_utc(self.clock.as_ref()),
                created_at_monotonic: self.clock.monotonic_seconds(),
                status,
                result: None,
                completed_at: None,
                extends_used: 0,
                typing_extends_used: 0,
                feedback_placeholder: normalize_optional_text(
                    new.feedback_placeholder.as_deref(),
                    PLACEHOLDER_MAX_LENGTH,
                ),
                header_label: normalize_optional_text(
                    new.header_label.as_deref(),
                    HEADER_LABEL_MAX_LENGTH,
                ),
                loop_id,
                loop_objective,
                loop_phase: normalize_optional_text(
                    new.loop_phase.as_deref(),
                    LOOP_LABEL_MAX_LENGTH,
                ),
                success_criteria,
                iteration_label: normalize_optional_text(
                    new.iteration_label.as_deref(),
                    LOOP_LABEL_MAX_LENGTH,
                ),
                prompt_images: new.prompt_images.into(),
            };
            state.tasks.insert(new.task_id.clone(), Arc::new(task));
            info!(
                "task added: {}, unanswered {}/{}",
                new.task_id,
                unanswered + 1,
                self.max_tasks
            );
            self.events_for(&state, [(new.task_id.as_str(), None, status)])
        };
        self.emit(events);
        self.persist();
        Ok(())
    }

    pub fn get_task(&self, task_id: &str) -> Option<Arc<Task>> {
        self.read().tasks.get(task_id).cloned()
    }

    /// All tasks in insertion order, answered ones included.
    pub fn get_all_tasks(&self) -> Vec<Arc<Task>> {
        self.read().tasks.values().cloned().collect()
    }

    pub fn get_first_incomplete_task(&self) -> Option<Arc<Task>> {
        self.read()
            .tasks
            .values()
            .find(|task| task.status != TaskStatus::Completed)
            .cloned()
    }

    pub fn has_tasks(&self) -> bool {
        !self.read().tasks.is_empty()
    }

    /// The tasks and the counts of one moment, which the task list needs to agree with itself.
    pub fn get_all_tasks_with_stats(&self) -> (Vec<Arc<Task>>, TaskCounts) {
        let state = self.read();
        (
            state.tasks.values().cloned().collect(),
            state.counts(self.max_tasks),
        )
    }

    pub fn get_task_count(&self) -> TaskCounts {
        self.read().counts(self.max_tasks)
    }

    /// Gives every unanswered task that did not get its own countdown the new default, and
    /// returns how many changed. Each of them sends an event whose old and new status are
    /// equal, so that subscribers re-read the countdown.
    pub fn update_auto_resubmit_timeout_for_all(&self, auto_resubmit_timeout: i64) -> usize {
        let auto_resubmit_timeout = clamp_timeout(auto_resubmit_timeout);
        let mut moved: Vec<(String, TaskStatus)> = Vec::new();
        let events = {
            let mut state = self.write();
            for (task_id, task) in state.tasks.iter_mut() {
                if task.status == TaskStatus::Completed || task.auto_resubmit_timeout_explicit {
                    continue;
                }
                if task.auto_resubmit_timeout != auto_resubmit_timeout {
                    let task = Arc::make_mut(task);
                    task.auto_resubmit_timeout = auto_resubmit_timeout;
                    moved.push((task_id.clone(), task.status));
                }
            }
            self.events_for(
                &state,
                moved
                    .iter()
                    .map(|(task_id, status)| (task_id.as_str(), Some(*status), *status)),
            )
        };
        if !moved.is_empty() {
            self.persist();
            self.emit(events);
        }
        moved.len()
    }

    /// The active task. An empty id counts as none, as in Python.
    pub fn get_active_task(&self) -> Option<Arc<Task>> {
        let state = self.read();
        let active = state
            .active_task_id
            .as_deref()
            .filter(|id| !id.is_empty())?;
        state.tasks.get(active).cloned()
    }

    /// Adds `seconds` to a task's countdown, within `limits`. On success the snapshot is
    /// written and an event with equal old and new status goes out.
    pub fn extend_task_deadline(
        &self,
        task_id: &str,
        seconds: i64,
        limits: ExtendLimits,
    ) -> Result<DeadlineState, DeadlineFailure> {
        self.change_deadline(task_id, |task| task.extend_deadline(seconds, limits))
    }

    /// Turns a task's countdown off. See [`Task::freeze_deadline`].
    pub fn freeze_task_deadline(&self, task_id: &str) -> Result<DeadlineState, DeadlineFailure> {
        self.change_deadline(task_id, Task::freeze_deadline)
    }

    fn change_deadline(
        &self,
        task_id: &str,
        change: impl FnOnce(&mut Task) -> Result<(), DeadlineError>,
    ) -> Result<DeadlineState, DeadlineFailure> {
        let (outcome, events) = {
            let mut state = self.write();
            let Some(task) = state.tasks.get_mut(task_id) else {
                return Err(DeadlineFailure {
                    error: DeadlineError::TaskNotFound,
                    state: DeadlineState {
                        extends_used: 0,
                        auto_resubmit_timeout: 0,
                    },
                });
            };
            let task = Arc::make_mut(task);
            let result = change(task);
            let after = DeadlineState {
                extends_used: task.extends_used,
                auto_resubmit_timeout: task.auto_resubmit_timeout,
            };
            let status = task.status;
            let events = self.events_for(&state, [(task_id, Some(status), status)]);
            (
                result.map(|()| after).map_err(|error| DeadlineFailure {
                    error,
                    state: after,
                }),
                events,
            )
        };
        if outcome.is_ok() {
            self.persist();
            self.emit(events);
        }
        outcome
    }

    /// Makes a task the active one. The task that was active goes back to pending. Making the
    /// active task active again changes nothing.
    pub fn set_active_task(&self, task_id: &str) -> Result<(), SetActiveError> {
        let events = {
            let mut state = self.write();
            let Some(target) = state.tasks.get(task_id) else {
                warn!("task not found: {task_id}");
                return Err(SetActiveError::NotFound);
            };
            if target.status == TaskStatus::Completed {
                warn!("task already completed, cannot activate: {task_id}");
                return Err(SetActiveError::Completed);
            }
            if state.active_task_id.as_deref() == Some(task_id)
                && target.status == TaskStatus::Active
            {
                debug!("task is already active, nothing to switch: {task_id}");
                return Ok(());
            }

            let old_active_id = state.active_task_id.clone();
            let mut old_active_status = None;
            if let Some(old_id) = old_active_id.as_deref().filter(|id| !id.is_empty())
                && let Some(old_task) = state.tasks.get_mut(old_id)
                && old_task.status == TaskStatus::Active
            {
                old_active_status = Some(old_task.status);
                Arc::make_mut(old_task).status = TaskStatus::Pending;
            }

            let new_task_old_status = state.tasks.get(task_id).map(|task| task.status);
            state.active_task_id = Some(task_id.to_owned());
            if let Some(task) = state.tasks.get_mut(task_id) {
                Arc::make_mut(task).status = TaskStatus::Active;
            }
            info!("switched to task: {task_id}");

            let mut changes: Vec<(&str, Option<TaskStatus>, TaskStatus)> = Vec::new();
            if let (Some(old_id), Some(old_status)) = (
                old_active_id.as_deref().filter(|id| !id.is_empty()),
                old_active_status,
            ) {
                changes.push((old_id, Some(old_status), TaskStatus::Pending));
            }
            changes.push((task_id, new_task_old_status, TaskStatus::Active));
            self.events_for(&state, changes)
        };
        self.emit(events);
        self.persist();
        Ok(())
    }

    /// Stores the answer and marks the task completed. The first answer counts: an answered
    /// task keeps its answer and its `completed_at`, and sends no more events.
    ///
    /// When the answered task was the active one, the first pending task in insertion order
    /// becomes active. The task stays in the queue for a few seconds, so that the agent can
    /// fetch the answer, and then the cleanup removes it. A loop task adds a round to the
    /// ledger.
    pub fn complete_task(&self, task_id: &str, result: TaskResult) -> Result<(), CompleteError> {
        let events = {
            let mut state = self.write();
            let State {
                tasks,
                active_task_id,
                ledger,
            } = &mut *state;
            let Some(existing) = tasks.get_mut(task_id) else {
                warn!("task not found: {task_id}");
                return Err(CompleteError::NotFound);
            };
            if existing.status == TaskStatus::Completed {
                info!("task already has an answer, ignoring the new one: {task_id}");
                return Err(CompleteError::AlreadyAnswered);
            }

            let old_status = existing.status;
            let now = PyDateTime::now_utc(self.clock.as_ref());
            let task = Arc::make_mut(existing);
            task.status = TaskStatus::Completed;
            task.completed_at = Some(now);
            if task.loop_id.as_deref().is_some_and(|id| !id.is_empty()) {
                ledger.record_round(task, &result, now);
            }
            task.result = Some(result);

            let mut changes = vec![(task_id.to_owned(), Some(old_status), TaskStatus::Completed)];
            if active_task_id.as_deref() == Some(task_id) {
                *active_task_id = None;
                info!("task completed, no active task now: {task_id}");
                for (next_id, next) in tasks.iter_mut() {
                    if next.status == TaskStatus::Pending {
                        *active_task_id = Some(next_id.clone());
                        Arc::make_mut(next).status = TaskStatus::Active;
                        info!("activated the next task: {next_id}");
                        changes.push((
                            next_id.clone(),
                            Some(TaskStatus::Pending),
                            TaskStatus::Active,
                        ));
                        break;
                    }
                }
            } else {
                info!("task completed: {task_id}");
            }
            info!("task {task_id} is marked completed and goes in 10 seconds");
            self.events_for(
                &state,
                changes
                    .iter()
                    .map(|(id, old, new)| (id.as_str(), *old, *new)),
            )
        };
        self.emit(events);
        self.persist();
        Ok(())
    }

    /// Removes a task at once. When it was the active one, the first other task that is pending
    /// or active takes its place.
    pub fn remove_task(&self, task_id: &str) -> Result<(), TaskNotFound> {
        let events = {
            let mut state = self.write();
            let Some(old_status) = state.tasks.get(task_id).map(|task| task.status) else {
                warn!("task not found: {task_id}");
                return Err(TaskNotFound);
            };
            let mut next_activated: Option<(String, TaskStatus)> = None;
            if state.active_task_id.as_deref() == Some(task_id) {
                state.active_task_id = None;
                let candidate = state
                    .tasks
                    .iter()
                    .find(|(id, task)| {
                        id.as_str() != task_id
                            && matches!(task.status, TaskStatus::Pending | TaskStatus::Active)
                    })
                    .map(|(id, task)| (id.clone(), task.status));
                if let Some((next_id, next_status)) = candidate {
                    state.active_task_id = Some(next_id.clone());
                    if let Some(task) = state.tasks.get_mut(&next_id) {
                        Arc::make_mut(task).status = TaskStatus::Active;
                    }
                    next_activated = Some((next_id, next_status));
                }
            }
            state.tasks.shift_remove(task_id);
            info!("task removed: {task_id}, {} left", state.tasks.len());

            let mut changes = vec![(task_id.to_owned(), Some(old_status), TaskStatus::Removed)];
            if let Some((next_id, next_status)) = next_activated
                && !next_id.is_empty()
            {
                changes.push((next_id, Some(next_status), TaskStatus::Active));
            }
            self.events_for(
                &state,
                changes
                    .iter()
                    .map(|(id, old, new)| (id.as_str(), *old, *new)),
            )
        };
        self.emit(events);
        self.persist();
        Ok(())
    }

    /// Removes every answered task at once. No events, and no snapshot change, as answered
    /// tasks are not in the snapshot.
    pub fn clear_completed_tasks(&self) -> usize {
        let mut state = self.write();
        let before = state.tasks.len();
        state
            .tasks
            .retain(|_, task| task.status != TaskStatus::Completed);
        let count = before - state.tasks.len();
        if count > 0 {
            info!("cleared {count} answered tasks");
        }
        count
    }

    /// Removes answered tasks that were answered more than `age_seconds` ago.
    pub fn cleanup_completed_tasks(&self, age_seconds: i64) -> usize {
        let now = PyDateTime::now_utc(self.clock.as_ref());
        let mut state = self.write();
        let expired: Vec<String> = state
            .tasks
            .iter()
            .filter(|(_, task)| task.status == TaskStatus::Completed)
            .filter_map(|(id, task)| {
                let age = now.seconds_since(&task.completed_at?)?;
                (age > age_seconds as f64).then(|| id.clone())
            })
            .collect();
        for id in &expired {
            state.tasks.shift_remove(id);
        }
        if !expired.is_empty() {
            info!("cleaned up {} answered tasks: {expired:?}", expired.len());
        }
        expired.len()
    }

    /// [`TaskQueue::cleanup_completed_tasks`] at most once per `throttle_seconds`. The task
    /// list route calls it as a safety net. The first call always runs.
    pub fn cleanup_completed_tasks_throttled(
        &self,
        age_seconds: i64,
        throttle_seconds: f64,
    ) -> usize {
        let now = self.clock.monotonic_seconds();
        {
            let mut last = self
                .last_hotpath_cleanup
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if now - *last < throttle_seconds {
                return 0;
            }
            *last = now;
        }
        self.cleanup_completed_tasks(age_seconds)
    }

    /// The loop ledger, newest loop first, each with its tasks that are still in the queue.
    pub fn get_loops_snapshot(&self) -> Vec<LoopSnapshot> {
        let state = self.read();
        state.ledger.snapshot(&state.tasks)
    }

    /// Starts the background task that removes answered tasks, once per `period`. The caller
    /// owns the returned handle and stops it with [`CleanupHandle::stop`]. It must run inside
    /// a tokio runtime.
    pub fn start_cleanup(self: &Arc<Self>, period: Duration) -> CleanupHandle {
        cleanup::spawn(Arc::clone(self), period)
    }

    fn read(&self) -> RwLockReadGuard<'_, State> {
        self.state.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn write(&self) -> RwLockWriteGuard<'_, State> {
        self.state.write().unwrap_or_else(PoisonError::into_inner)
    }

    /// Events for the changes of one operation. Each carries the counts after the operation.
    fn events_for<'a>(
        &self,
        state: &State,
        changes: impl IntoIterator<Item = (&'a str, Option<TaskStatus>, TaskStatus)>,
    ) -> Vec<TaskEvent> {
        let stats = state.counts(self.max_tasks);
        changes
            .into_iter()
            .map(|(task_id, old_status, new_status)| TaskEvent {
                task_id: task_id.to_owned(),
                old_status,
                new_status,
                stats,
            })
            .collect()
    }

    fn emit(&self, events: Vec<TaskEvent>) {
        for event in events {
            // No receiver is not an error. Nobody is listening yet.
            let _ = self.events.send(event);
        }
    }

    /// Writes the snapshot file. A failure is logged and does not stop the queue.
    fn persist(&self) {
        let Some(path) = self.persist_path.as_deref() else {
            return;
        };
        if path.exists() || !path.exists() {
            return;
        }
        let _writer = self
            .persist_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let text = {
            let state = self.read();
            persist::render(&state, PyDateTime::now_utc(self.clock.as_ref()))
        };
        match persist::store(path, text.as_deref()) {
            Ok(()) if text.is_none() => debug!("the task snapshot is empty, the file was removed"),
            Ok(()) => debug!("the task snapshot was saved"),
            Err(error) => warn!("saving the tasks failed, the queue goes on: {error}"),
        }
    }
}

/// `<= 0` turns the countdown off. Anything else is held between the minimum and the maximum.
fn clamp_timeout(seconds: i64) -> i64 {
    if seconds <= 0 {
        0
    } else {
        seconds.clamp(AUTO_RESUBMIT_TIMEOUT_MIN, AUTO_RESUBMIT_TIMEOUT_MAX)
    }
}

/// Creates the directory of the snapshot file and checks that a file can be made in it.
/// `os.access` has no counterpart in the standard library, so a probe file is made and
/// removed. That asks the question that `os.access(dir, W_OK | X_OK)` asks.
fn prepare_directory(path: &Path) -> io::Result<()> {
    let dir = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    fs::create_dir_all(dir)?;
    tempfile::Builder::new()
        .prefix(".tasks_probe_")
        .tempfile_in(dir)?;
    Ok(())
}
