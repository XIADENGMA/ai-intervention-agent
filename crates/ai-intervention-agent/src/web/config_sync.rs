//! Hot reload: how a change of the config reaches the running parts. Port of
//! `web_ui_config_sync.py`.
//!
//! The manager of the config runs its callbacks, in the order they were registered, after a
//! change of the file or of a request. The Web UI of Python registers three of them. Two are
//! here:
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
//! Python registers the callbacks when the first request comes. [`register`] does it when the
//! server starts, so no route has to call it.

use std::sync::{Arc, Mutex, PoisonError, Weak};

use serde_json::{Map, Value, json};

use crate::clock::Clock;
use crate::config::ConfigHandle;
use crate::config::manager::ConfigCallback;
use crate::config::network::validate_auto_resubmit_timeout;
use crate::config::pyint::parse_int;
use crate::constants::AUTO_RESUBMIT_TIMEOUT_DEFAULT;
use crate::tasks::TaskQueue;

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

/// Python's `int(value)` for the values a TOML file holds, and `None` where it raises.
fn python_int(value: &Value) -> Option<i128> {
    match value {
        Value::Bool(flag) => Some(i128::from(*flag)),
        Value::Number(number) => number
            .as_i64()
            .map(i128::from)
            .or_else(|| number.as_u64().map(i128::from))
            // `int(float)` cuts the fraction. A JSON number is never NaN or infinite.
            .or_else(|| number.as_f64().map(|float| float.trunc() as i128)),
        Value::String(text) => parse_int(text),
        _ => None,
    }
}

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
    match python_int(&raw) {
        // A number beyond `i64` is clamped to the same end that a smaller one reaches.
        Some(seconds) => {
            validate_auto_resubmit_timeout(i64::try_from(seconds).unwrap_or(if seconds < 0 {
                i64::MIN
            } else {
                i64::MAX
            }))
        }
        None => AUTO_RESUBMIT_TIMEOUT_DEFAULT,
    }
}

/// The countdown that a new task gets now. A handle without a manager has no table to read, so
/// it answers from its validated snapshot.
pub fn default_auto_resubmit_timeout(config: &ConfigHandle) -> i64 {
    match config.manager() {
        Some(manager) => default_timeout_of(&manager.get_section("feedback")),
        None => config.snapshot().feedback.frontend_countdown,
    }
}

/// `_sync_existing_tasks_timeout_from_config` with the state that its module variables hold.
pub struct TimeoutSync {
    config: Weak<ConfigHandle>,
    tasks: Arc<TaskQueue>,
    single: SingleTask,
    /// `_LAST_APPLIED_AUTO_RESUBMIT_TIMEOUT`.
    last_applied: Mutex<Option<i64>>,
}

impl TimeoutSync {
    pub fn new(config: Weak<ConfigHandle>, tasks: Arc<TaskQueue>, single: SingleTask) -> Self {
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

/// Register the callbacks on the manager of the config of `state`. Returns whether it did: a
/// config without a manager has no file and nothing that changes.
///
/// The manager runs its callbacks in the order they were registered. Its own one, which
/// rebuilds the snapshot, came first when the handle was made. The event goes before the
/// countdown, which is the order that Python reaches once the page has made its first requests.
pub fn register(state: &AppState) -> bool {
    let Some(manager) = state.config.manager() else {
        return false;
    };

    let event = Arc::new(ChangedEvent::new(
        state.events.clone(),
        Arc::clone(&state.clock),
    ));
    let on_change: ConfigCallback = Arc::new(move || event.emit());
    manager.register_config_change_callback(on_change);
    tracing::debug!("已注册 config_changed SSE 推送回调（让客户端在配置变更时主动提示）");

    // The manager holds the callback and the handle holds the manager, so the callback holds
    // the handle only weakly.
    let timeouts = Arc::new(TimeoutSync::new(
        Arc::downgrade(&state.config),
        Arc::clone(&state.tasks),
        state.single.clone(),
    ));
    timeouts.record_baseline();
    let on_change: ConfigCallback = Arc::new(move || timeouts.apply());
    manager.register_config_change_callback(on_change);
    tracing::debug!("已注册 feedback.frontend_countdown 热更新回调（同步已存在任务倒计时）");
    true
}
