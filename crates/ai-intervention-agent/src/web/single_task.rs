//! The question the Web UI process was started for, and the hot reload of the task countdown.
//!
//! Before the task queue existed, a Web UI process served one question. `WebFeedbackUI` still
//! keeps it in `current_prompt` and the fields next to it. `GET /api/config` shows it when the
//! queue holds no task, and `/api/update` and `/api/submit` change it. [`SingleTask`] is that
//! state. The process that starts the server fills it from the command line with [`SingleTask::reset`].
//!
//! The countdown follows the setting `feedback.frontend_countdown`. A task that came without a
//! countdown of its own gets the default of the setting, and so does the single question while its
//! countdown was not named by a caller. The first `GET /api/config` registers the callback that
//! carries a change of the setting to the tasks that wait (`_ensure_task_queue_runtime_hooks_registered`
//! and `_sync_existing_tasks_timeout_from_config`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::sync::broadcast::error::RecvError;

use crate::config::network::validate_auto_resubmit_timeout;
use crate::config::{Config, ConfigCallback};
use crate::constants::AUTO_RESUBMIT_TIMEOUT_DEFAULT;
use crate::tasks::TaskQueue;

use super::state::AppState;

/// `current_prompt`, `current_options`, `current_options_defaults`, `current_task_id`,
/// `current_auto_resubmit_timeout`, `_single_task_timeout_explicit`, `has_content` and
/// `initial_empty` of `WebFeedbackUI`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SingleTaskState {
    pub prompt: String,
    pub options: Vec<String>,
    /// The default tick of each option, by position.
    pub options_defaults: Vec<bool>,
    pub task_id: Option<String>,
    /// The countdown in seconds. A setting that the caller did not name follows the config.
    pub auto_resubmit_timeout: i64,
    /// A caller named the countdown, so a change of the default leaves it alone.
    pub timeout_explicit: bool,
    pub has_content: bool,
    pub initial_empty: bool,
}

impl SingleTaskState {
    /// What `WebFeedbackUI.__init__` makes of its arguments. The countdown was not named by a
    /// caller, so it follows the config. A prompt that is empty means that the page starts empty.
    pub fn new(
        prompt: &str,
        options: &[String],
        task_id: Option<&str>,
        auto_resubmit_timeout: i64,
    ) -> Self {
        Self {
            prompt: prompt.to_owned(),
            options: options.to_vec(),
            options_defaults: Vec::new(),
            task_id: task_id.map(str::to_owned),
            auto_resubmit_timeout,
            timeout_explicit: false,
            has_content: !prompt.is_empty(),
            initial_empty: prompt.is_empty(),
        }
    }
}

impl Default for SingleTaskState {
    fn default() -> Self {
        Self::new("", &[], None, AUTO_RESUBMIT_TIMEOUT_DEFAULT)
    }
}

/// The state of the single question, with the bookkeeping of the countdown callback.
#[derive(Default)]
pub struct SingleTask {
    state: Mutex<SingleTaskState>,
    hook_registered: AtomicBool,
    /// `_LAST_APPLIED_AUTO_RESUBMIT_TIMEOUT`.
    last_applied: Mutex<Option<i64>>,
}

impl SingleTask {
    pub fn new(state: SingleTaskState) -> Self {
        Self {
            state: Mutex::new(state),
            ..Self::default()
        }
    }

    /// The state, locked (`self._state_lock`). A holder that panicked leaves the data as it was.
    pub fn lock(&self) -> MutexGuard<'_, SingleTaskState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn snapshot(&self) -> SingleTaskState {
        self.lock().clone()
    }

    /// Replace the state, as the start of the process does with its arguments.
    pub fn reset(&self, state: SingleTaskState) {
        *self.lock() = state;
    }
}

/// `_get_default_auto_resubmit_timeout_from_config`: the countdown of a task that does not name
/// one, as the page and the queue hold it. The setting is 0 (off) or 10 to 3600.
pub fn default_auto_resubmit_timeout(config: &Config) -> i64 {
    validate_auto_resubmit_timeout(config.feedback.frontend_countdown)
}

/// `_sync_existing_tasks_timeout_from_config`: the callback of a change of the config. A new
/// default goes to the tasks that wait, and to the single question when no caller named its
/// countdown. The same value as the last one applied does nothing.
fn sync_existing_tasks_timeout(config: &Config, tasks: &TaskQueue, single: &SingleTask) {
    let new_timeout = default_auto_resubmit_timeout(config);
    {
        let mut last = single
            .last_applied
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if *last == Some(new_timeout) {
            return;
        }
        *last = Some(new_timeout);
    }
    let updated = tasks.update_auto_resubmit_timeout_for_all(new_timeout);
    if updated > 0 {
        tracing::info!(
            "config change: set auto_resubmit_timeout of {updated} unfinished tasks to {new_timeout} seconds"
        );
    }
    let mut state = single.lock();
    if !state.timeout_explicit {
        state.auto_resubmit_timeout = new_timeout;
    }
}

/// `_ensure_task_queue_runtime_hooks_registered`: on the first call, register the callback that
/// carries a change of `feedback.frontend_countdown` to the tasks. It records the default now as
/// the baseline and changes no task. Later calls do nothing.
///
/// With a config manager the callback runs inside the change, after the handle took the new
/// snapshot, as in Python. A handle without a manager (a test) has no callbacks, so a task
/// follows its change feed and applies it a moment later.
pub fn ensure_task_queue_runtime_hooks(state: &AppState) {
    let single = &state.single_task;
    if single.hook_registered.swap(true, Ordering::AcqRel) {
        return;
    }
    let config = state.config.snapshot();
    *single
        .last_applied
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(default_auto_resubmit_timeout(&config));

    let tasks = Arc::clone(&state.tasks);
    let single = Arc::clone(&state.single_task);
    let handle = Arc::downgrade(&state.config);
    if let Some(manager) = state.config.manager() {
        let callback: ConfigCallback = Arc::new(move || {
            if let Some(handle) = handle.upgrade() {
                sync_existing_tasks_timeout(&handle.snapshot(), &tasks, &single);
            }
        });
        manager.register_config_change_callback(callback);
        return;
    }
    let mut changes = state.config.subscribe();
    tokio::spawn(async move {
        loop {
            let config = match changes.recv().await {
                Ok(change) => change.config,
                Err(RecvError::Lagged(_)) => match handle.upgrade() {
                    Some(handle) => handle.snapshot(),
                    None => return,
                },
                Err(RecvError::Closed) => return,
            };
            let (tasks, single) = (Arc::clone(&tasks), Arc::clone(&single));
            // The queue writes its snapshot file, so the work stays off the runtime threads.
            let _ = tokio::task::spawn_blocking(move || {
                sync_existing_tasks_timeout(&config, &tasks, &single);
            })
            .await;
        }
    });
}

#[cfg(test)]
mod tests {
    use crate::clock::{Clock, ManualClock};
    use crate::tasks::{DEFAULT_MAX_TASKS, NewTask};

    use super::*;

    fn config_with_countdown(value: i64) -> Config {
        let mut config = Config::default();
        config.feedback.frontend_countdown = value;
        config
    }

    fn queue() -> TaskQueue {
        let clock: Arc<dyn Clock> = Arc::new(ManualClock::new(1_700_000_000.0));
        TaskQueue::new(DEFAULT_MAX_TASKS, None, clock)
    }

    fn timeout_of(tasks: &TaskQueue, task_id: &str) -> i64 {
        tasks
            .get_task(task_id)
            .map(|task| task.auto_resubmit_timeout)
            .expect("the task is in the queue")
    }

    #[test]
    fn a_new_state_is_what_init_makes_of_its_arguments() {
        let options = vec!["a".to_owned(), "b".to_owned()];
        let cases = [
            ("", vec![], None, 240, false),
            ("question", options.clone(), Some("t1"), 60, true),
            (" ", vec![], None, 0, true),
            ("\n", options, Some(""), 3600, true),
        ];
        for (prompt, options, task_id, timeout, has_content) in cases {
            let state = SingleTaskState::new(prompt, &options, task_id, timeout);
            assert_eq!(state.prompt, prompt);
            assert_eq!(state.options, options);
            assert!(state.options_defaults.is_empty());
            assert_eq!(state.task_id.as_deref(), task_id);
            assert_eq!(state.auto_resubmit_timeout, timeout);
            assert!(!state.timeout_explicit, "{prompt:?}");
            assert_eq!(state.has_content, has_content, "{prompt:?}");
            assert_eq!(state.initial_empty, !has_content, "{prompt:?}");
        }
        assert_eq!(
            SingleTaskState::default(),
            SingleTaskState::new("", &[], None, 240)
        );
    }

    #[test]
    fn the_default_countdown_is_off_or_held_between_the_limits() {
        let cases = [
            (i64::MIN, 0),
            (-5, 0),
            (0, 0),
            (1, 10),
            (9, 10),
            (10, 10),
            (240, 240),
            (3600, 3600),
            (3601, 3600),
            (i64::MAX, 3600),
        ];
        for (setting, want) in cases {
            assert_eq!(
                default_auto_resubmit_timeout(&config_with_countdown(setting)),
                want,
                "{setting}"
            );
        }
    }

    #[test]
    fn a_new_default_reaches_the_waiting_tasks_and_the_unnamed_single_question() {
        let tasks = queue();
        let mut own = NewTask::new("own", "p");
        own.auto_resubmit_timeout = 500;
        own.auto_resubmit_timeout_explicit = true;
        tasks.add_task(NewTask::new("plain", "p")).expect("fits");
        tasks.add_task(own).expect("fits");
        let single = SingleTask::default();

        sync_existing_tasks_timeout(&config_with_countdown(60), &tasks, &single);

        assert_eq!(timeout_of(&tasks, "plain"), 60);
        assert_eq!(timeout_of(&tasks, "own"), 500);
        assert_eq!(single.lock().auto_resubmit_timeout, 60);
    }

    #[test]
    fn a_countdown_that_a_caller_named_stays_on_the_single_question() {
        let tasks = queue();
        let single = SingleTask::default();
        single.lock().timeout_explicit = true;
        single.lock().auto_resubmit_timeout = 500;

        sync_existing_tasks_timeout(&config_with_countdown(60), &tasks, &single);

        assert_eq!(single.lock().auto_resubmit_timeout, 500);
    }

    #[test]
    fn the_value_applied_last_is_not_applied_again() {
        let tasks = queue();
        let single = SingleTask::default();
        tasks.add_task(NewTask::new("plain", "p")).expect("fits");
        sync_existing_tasks_timeout(&config_with_countdown(60), &tasks, &single);
        assert_eq!(timeout_of(&tasks, "plain"), 60);

        // Something else moved both values. The same setting again changes nothing.
        single.lock().auto_resubmit_timeout = 99;
        sync_existing_tasks_timeout(&config_with_countdown(60), &tasks, &single);
        assert_eq!(single.lock().auto_resubmit_timeout, 99);

        sync_existing_tasks_timeout(&config_with_countdown(70), &tasks, &single);
        assert_eq!(timeout_of(&tasks, "plain"), 70);
        assert_eq!(single.lock().auto_resubmit_timeout, 70);
    }

    #[test]
    fn a_setting_below_the_limits_is_held_before_it_is_compared() {
        let tasks = queue();
        let single = SingleTask::default();
        tasks.add_task(NewTask::new("plain", "p")).expect("fits");
        sync_existing_tasks_timeout(&config_with_countdown(3), &tasks, &single);
        assert_eq!(timeout_of(&tasks, "plain"), 10);
        assert_eq!(single.lock().auto_resubmit_timeout, 10);
        // 4 is held to 10 too, which is the value applied last.
        single.lock().auto_resubmit_timeout = 99;
        sync_existing_tasks_timeout(&config_with_countdown(4), &tasks, &single);
        assert_eq!(single.lock().auto_resubmit_timeout, 99);
    }

    #[test]
    fn a_reset_replaces_the_whole_state() {
        let single = SingleTask::default();
        single.lock().timeout_explicit = true;
        single.reset(SingleTaskState::new("again", &[], Some("t9"), 30));
        let state = single.snapshot();
        assert_eq!(state.prompt, "again");
        assert_eq!(state.task_id.as_deref(), Some("t9"));
        assert!(!state.timeout_explicit);
    }
}
