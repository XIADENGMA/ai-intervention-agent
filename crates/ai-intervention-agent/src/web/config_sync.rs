//! Hot reload: how a change of the config reaches the running parts. Port of
//! `web_ui_config_sync.py`.
//!
//! The manager of the config runs its callbacks, in the order they were registered, after a
//! change of the file or of a request. A handle without a manager has no file, and runs the
//! callbacks registered on it inside the change in the same way. The Web UI of Python registers
//! three of them. Two are here:
//!
//! * [`TimeoutSync`] gives the unanswered tasks the new default countdown, and the single task
//!   too when nobody chose its countdown.
//! * [`ChangedEvent`] tells the open pages with a `config_changed` event, so that they offer a
//!   refresh.
//!
//! The third, `_sync_network_security_from_config`, has no counterpart. The access list is
//! built from the snapshot of the config, and `AppState::access_policy` builds it again when
//! the snapshot is another one.
//!
//! Python registers each callback once, when a request first needs it. The countdown callback
//! goes in on the first `GET /api/config` ([`ensure_task_queue_runtime_hooks`]). The event
//! callback goes in on the first request of any kind ([`ensure_base_config_runtime_hooks`]),
//! and the process calls that one when it starts. A page cannot listen for events before its
//! first request, so nobody can tell the difference.

use std::sync::{Arc, Mutex, Once, PoisonError, Weak};

use serde_json::{Map, Value, json};

use crate::clock::Clock;
use crate::config::ConfigHandle;
use crate::config::manager::ConfigCallback;
use crate::config::network::validate_auto_resubmit_timeout;
use crate::constants::AUTO_RESUBMIT_TIMEOUT_DEFAULT;
use crate::tasks::TaskQueue;

use super::countdown::{self, int_from_value};
use super::single_task::SingleTask;
use super::sse::EventBus;
use super::state::AppState;

/// The name of the event on the bus.
pub const CONFIG_CHANGED: &str = "config_changed";

/// `_CONFIG_CHANGED_EMIT_DEBOUNCE_S`: after an event, the callbacks of the next quarter second
/// send none. An editor that saves a file twice makes the modification time change twice within
/// a few milliseconds, and the page would show its toast twice.
pub const CONFIG_CHANGED_EMIT_DEBOUNCE_SECONDS: f64 = 0.25;

/// What the event says. The page shows the hint when it has no text of its own.
const CHANGED_REASON: &str = "config_file_modified";
const CHANGED_HINT: &str = "The config file changed. Refresh the page to see the latest content.";

/// `_get_default_auto_resubmit_timeout_from_config` over the `[feedback]` table that it reads: the
/// countdown that a new task gets, from `frontend_countdown`, or from the older key
/// `auto_resubmit_timeout` when that one is not there. A value that cannot be read gives the
/// built-in default.
///
/// The manager hands out a validated table, so a value of the wrong kind or range reaches this
/// only through a caller that builds the table by hand. Python answers for those too, and so
/// does this.
pub fn default_timeout_of(feedback: &Map<String, Value>) -> i64 {
    let raw = feedback
        .get("frontend_countdown")
        .or_else(|| feedback.get("auto_resubmit_timeout"))
        .cloned()
        .unwrap_or_else(|| Value::from(AUTO_RESUBMIT_TIMEOUT_DEFAULT));
    int_from_value(&raw).map_or(
        AUTO_RESUBMIT_TIMEOUT_DEFAULT,
        validate_auto_resubmit_timeout,
    )
}

/// The countdown that a new task gets now. A handle without a manager has no table to read, so
/// it answers from its snapshot, as `countdown::default_auto_resubmit_timeout` does.
pub fn default_auto_resubmit_timeout(config: &ConfigHandle) -> i64 {
    match config.manager() {
        Some(manager) => default_timeout_of(&manager.get_section("feedback")),
        None => countdown::default_auto_resubmit_timeout(&config.snapshot()),
    }
}

/// `_sync_existing_tasks_timeout_from_config` with the state that its module variables hold.
pub struct TimeoutSync {
    config: Weak<ConfigHandle>,
    tasks: Arc<TaskQueue>,
    single: Arc<SingleTask>,
    /// `_LAST_APPLIED_AUTO_RESUBMIT_TIMEOUT`.
    last_applied: Mutex<Option<i64>>,
}

impl TimeoutSync {
    pub fn new(config: Weak<ConfigHandle>, tasks: Arc<TaskQueue>, single: Arc<SingleTask>) -> Self {
        Self {
            config,
            tasks,
            single,
            last_applied: Mutex::new(None),
        }
    }

    fn default_timeout(&self) -> Option<i64> {
        self.config
            .upgrade()
            .map(|config| default_auto_resubmit_timeout(&config))
    }

    /// The baseline that the registration notes. It changes no task: only a later change of the
    /// config does.
    pub fn record_baseline(&self) {
        let baseline = self.default_timeout();
        *self
            .last_applied
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = baseline;
    }

    /// The callback. The countdown goes to the tasks only when it differs from the one applied
    /// last, so a change of another key leaves the tasks alone.
    pub fn apply(&self) {
        let Some(new_timeout) = self.default_timeout() else {
            return;
        };
        {
            let mut last = self
                .last_applied
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if *last == Some(new_timeout) {
                return;
            }
            *last = Some(new_timeout);
        }
        let updated = self.tasks.update_auto_resubmit_timeout_for_all(new_timeout);
        if updated > 0 {
            tracing::info!(
                "配置变更：已将 {updated} 个未完成任务的 auto_resubmit_timeout 同步为 {new_timeout} 秒"
            );
        }
        let mut single = self.single.lock();
        if !single.timeout_explicit {
            single.auto_resubmit_timeout = new_timeout;
        }
    }
}

/// `_emit_config_changed_to_sse_bus` with the state that its module variables hold.
pub struct ChangedEvent {
    events: EventBus,
    clock: Arc<dyn Clock>,
    /// `_last_emit_monotonic`. Python starts it at zero, which is long before the first
    /// reading of the monotonic clock of a computer that has been running. This clock starts
    /// at zero with the process, so the start is "never" and not zero.
    last_emit: Mutex<Option<f64>>,
}

impl ChangedEvent {
    pub fn new(events: EventBus, clock: Arc<dyn Clock>) -> Self {
        Self {
            events,
            clock,
            last_emit: Mutex::new(None),
        }
    }

    /// The callback: one `config_changed` event, unless one went out in the last quarter second.
    pub fn emit(&self) {
        if self.clock.monotonic_seconds() >= 0.0 {
            return;
        }
        let now = self.clock.monotonic_seconds();
        {
            let mut last = self
                .last_emit
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if let Some(before) = *last
                && now - before < CONFIG_CHANGED_EMIT_DEBOUNCE_SECONDS
            {
                tracing::debug!(
                    "config_changed 事件被 debounce 抑制（距上次 emit {:.0} ms < {:.0} ms 窗口）",
                    (now - before) * 1000.0,
                    CONFIG_CHANGED_EMIT_DEBOUNCE_SECONDS * 1000.0
                );
                return;
            }
            *last = Some(now);
        }
        self.events.emit(
            CONFIG_CHANGED,
            &json!({ "reason": CHANGED_REASON, "hint": CHANGED_HINT }),
        );
        tracing::debug!("config_changed 事件已通过 SSE 总线广播");
    }
}

/// The `_*_CALLBACK_REGISTERED` flags with their locks. A registration runs once, and a second
/// request that arrives while it runs waits for it.
pub struct Hooks {
    base: Once,
    task_queue: Once,
}

impl Hooks {
    pub const fn new() -> Self {
        Self {
            base: Once::new(),
            task_queue: Once::new(),
        }
    }
}

impl Default for Hooks {
    fn default() -> Self {
        Self::new()
    }
}

/// Put `callback` where the config runs its callbacks: on the manager, or on a handle that has
/// none.
fn subscribe(config: &ConfigHandle, callback: ConfigCallback) {
    match config.manager() {
        Some(manager) => manager.register_config_change_callback(callback),
        None => config.register_local_change_callback(callback),
    }
}

/// `WebFeedbackUI._ensure_base_config_runtime_hooks_registered`: on the first call, register the
/// callback that sends `config_changed`. Later calls do nothing.
pub fn ensure_base_config_runtime_hooks(state: &AppState) {
    state.hooks.base.call_once(|| {
        let event = Arc::new(ChangedEvent::new(
            state.events.clone(),
            Arc::clone(&state.clock),
        ));
        subscribe(&state.config, Arc::new(move || event.emit()));
        tracing::debug!("已注册 config_changed SSE 推送回调（让客户端在配置变更时主动提示）");
    });
}

/// `WebFeedbackUI._ensure_task_queue_runtime_hooks_registered`: on the first call, register the
/// callback that carries a change of `feedback.frontend_countdown` to the tasks. It notes the
/// default of the moment as its baseline and changes no task. Later calls do nothing.
///
/// The callback runs inside the change, after the handle took the new snapshot, as in Python.
pub fn ensure_task_queue_runtime_hooks(state: &AppState) {
    state.hooks.task_queue.call_once(|| {
        // The manager holds the callback and the handle holds the manager, so the callback holds
        // the handle only weakly.
        let timeouts = Arc::new(TimeoutSync::new(
            Arc::downgrade(&state.config),
            Arc::clone(&state.tasks),
            Arc::clone(&state.single_task),
        ));
        let on_change = Arc::clone(&timeouts);
        subscribe(&state.config, Arc::new(move || on_change.apply()));
        timeouts.record_baseline();
        tracing::debug!("已注册 feedback.frontend_countdown 热更新回调（同步已存在任务倒计时）");
    });
}

#[cfg(test)]
mod tests {
    use crate::clock::ManualClock;
    use crate::config::Config;
    use crate::tasks::{DEFAULT_MAX_TASKS, NewTask};

    use super::*;

    fn handle_with_countdown(value: i64) -> Arc<ConfigHandle> {
        let mut config = Config::default();
        config.feedback.frontend_countdown = value;
        Arc::new(ConfigHandle::new(config))
    }

    fn set_countdown(handle: &ConfigHandle, value: i64) {
        let mut config = Config::clone(&handle.snapshot());
        config.feedback.frontend_countdown = value;
        handle.replace(config);
    }

    fn queue() -> Arc<TaskQueue> {
        let clock: Arc<dyn Clock> = Arc::new(ManualClock::new(1_700_000_000.0));
        Arc::new(TaskQueue::new(DEFAULT_MAX_TASKS, None, clock))
    }

    fn timeout_of(tasks: &TaskQueue, task_id: &str) -> i64 {
        tasks
            .get_task(task_id)
            .map(|task| task.auto_resubmit_timeout)
            .expect("the task is in the queue")
    }

    fn sync_of(
        handle: &Arc<ConfigHandle>,
        tasks: &Arc<TaskQueue>,
        single: &Arc<SingleTask>,
    ) -> TimeoutSync {
        TimeoutSync::new(
            Arc::downgrade(handle),
            Arc::clone(tasks),
            Arc::clone(single),
        )
    }

    #[test]
    fn a_new_default_reaches_the_waiting_tasks_and_the_unnamed_single_question() {
        let tasks = queue();
        let mut own = NewTask::new("own", "p");
        own.auto_resubmit_timeout = 500;
        own.auto_resubmit_timeout_explicit = true;
        tasks.add_task(NewTask::new("plain", "p")).expect("fits");
        tasks.add_task(own).expect("fits");
        let single = Arc::new(SingleTask::default());
        let handle = handle_with_countdown(60);

        sync_of(&handle, &tasks, &single).apply();

        assert_eq!(timeout_of(&tasks, "plain"), 60);
        assert_eq!(timeout_of(&tasks, "own"), 500);
        assert_eq!(single.lock().auto_resubmit_timeout, 60);
    }

    #[test]
    fn a_countdown_that_a_caller_named_stays_on_the_single_question() {
        let tasks = queue();
        let single = Arc::new(SingleTask::default());
        single.lock().timeout_explicit = true;
        single.lock().auto_resubmit_timeout = 500;
        let handle = handle_with_countdown(60);

        sync_of(&handle, &tasks, &single).apply();

        assert_eq!(single.lock().auto_resubmit_timeout, 500);
    }

    #[test]
    fn the_value_applied_last_is_not_applied_again() {
        let tasks = queue();
        let single = Arc::new(SingleTask::default());
        tasks.add_task(NewTask::new("plain", "p")).expect("fits");
        let handle = handle_with_countdown(60);
        let sync = sync_of(&handle, &tasks, &single);
        sync.apply();
        assert_eq!(timeout_of(&tasks, "plain"), 60);

        // Something else moved both values. The same setting again changes nothing.
        single.lock().auto_resubmit_timeout = 99;
        sync.apply();
        assert_eq!(single.lock().auto_resubmit_timeout, 99);

        set_countdown(&handle, 70);
        sync.apply();
        assert_eq!(timeout_of(&tasks, "plain"), 70);
        assert_eq!(single.lock().auto_resubmit_timeout, 70);
    }

    #[test]
    fn a_setting_below_the_limits_is_held_before_it_is_compared() {
        let tasks = queue();
        let single = Arc::new(SingleTask::default());
        tasks.add_task(NewTask::new("plain", "p")).expect("fits");
        let handle = handle_with_countdown(3);
        let sync = sync_of(&handle, &tasks, &single);
        sync.apply();
        assert_eq!(timeout_of(&tasks, "plain"), 10);
        assert_eq!(single.lock().auto_resubmit_timeout, 10);
        // 4 is held to 10 too, which is the value applied last.
        single.lock().auto_resubmit_timeout = 99;
        set_countdown(&handle, 4);
        sync.apply();
        assert_eq!(single.lock().auto_resubmit_timeout, 99);
    }

    #[test]
    fn the_baseline_changes_no_task_and_counts_as_the_value_applied_last() {
        let tasks = queue();
        let single = Arc::new(SingleTask::default());
        tasks.add_task(NewTask::new("plain", "p")).expect("fits");
        let handle = handle_with_countdown(60);
        let sync = sync_of(&handle, &tasks, &single);

        sync.record_baseline();
        assert_eq!(timeout_of(&tasks, "plain"), 240);
        sync.apply();
        assert_eq!(timeout_of(&tasks, "plain"), 240, "the same setting again");

        set_countdown(&handle, 61);
        sync.apply();
        assert_eq!(timeout_of(&tasks, "plain"), 61);
    }

    #[test]
    fn the_callbacks_are_registered_once_however_often_the_hooks_are_asked_for() {
        let state = AppState::for_tests();
        let before = Arc::strong_count(&state.tasks);
        for _ in 0..3 {
            ensure_task_queue_runtime_hooks(&state);
            ensure_base_config_runtime_hooks(&state);
        }
        // The one countdown callback holds one handle on the queue.
        assert_eq!(Arc::strong_count(&state.tasks), before + 1);

        state
            .tasks
            .add_task(NewTask::new("plain", "p"))
            .expect("fits");
        set_countdown(&state.config, 70);
        assert_eq!(timeout_of(&state.tasks, "plain"), 70);
        assert_eq!(
            state.events.history_snapshot().len(),
            1,
            "one change, one event"
        );
    }
}
