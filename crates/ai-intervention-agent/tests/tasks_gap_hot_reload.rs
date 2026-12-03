//! The hot reload of the countdown of tasks that wait.
//!
//! Locks `tests/test_task_timeout_explicit_guard_r702.py::TestRegistrationDoesNotSync`: the
//! registration of the callback records the setting as the baseline and changes no task. The
//! Python test reads the source of the registration. Here the task queue and the config are real,
//! and the test looks at the tasks. `TestExplicitTimeoutSkipsHotReloadSync` is replayed on the
//! queue by `vectors_tasks_gap_queue`. The second test here walks the whole path, from a change of
//! the config to the countdown of the tasks.

use std::sync::Arc;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::tasks::{DEFAULT_MAX_TASKS, NewTask, TaskQueue};
use ai_intervention_agent::web::AppState;
use ai_intervention_agent::web::hosts::FixedCards;
use ai_intervention_agent::web::single_task::ensure_task_queue_runtime_hooks;
use ai_intervention_agent::web::state::WebSettings;
use serde_json::json;

const FOLLOWS: &str = "follows-the-config";
const OWN: &str = "has-its-own-countdown";

struct Rig {
    state: AppState,
    config: Arc<ConfigHandle>,
    tasks: Arc<TaskQueue>,
}

impl Rig {
    /// A Web UI whose config gives `countdown` seconds. One task follows the config, and one has
    /// a countdown that a caller named.
    fn new(countdown: i64) -> Self {
        let clock = Arc::new(ManualClock::new(1_700_000_000.0));
        let mut config = Config::default();
        config.feedback.frontend_countdown = countdown;
        let config = Arc::new(ConfigHandle::new(config));
        let tasks = Arc::new(TaskQueue::new(DEFAULT_MAX_TASKS, None, clock.clone()));
        tasks.add_task(NewTask::new(FOLLOWS, "p")).expect("fits");
        let mut own = NewTask::new(OWN, "p");
        own.auto_resubmit_timeout = 500;
        own.auto_resubmit_timeout_explicit = true;
        tasks.add_task(own).expect("fits");
        let state = AppState::with_parts(
            "127.0.0.1".to_owned(),
            8081,
            Arc::clone(&config),
            WebSettings::default(),
            clock.clone(),
            Arc::new(FixedCards::default()),
            Arc::clone(&tasks),
            Arc::new(NotificationManager::new(
                SettingsHandle::default(),
                clock,
                None,
            )),
        );
        Self {
            state,
            config,
            tasks,
        }
    }

    fn timeout_of(&self, task_id: &str) -> i64 {
        self.tasks
            .get_task(task_id)
            .map(|task| task.auto_resubmit_timeout)
            .expect("the task is in the queue")
    }

    fn set_countdown(&self, seconds: i64) {
        let changes = json!({"frontend_countdown": seconds})
            .as_object()
            .cloned()
            .unwrap_or_default();
        self.config.update("feedback", &changes).expect("update");
    }
}

#[test]
fn registering_the_callback_changes_no_task() {
    let rig = Rig::new(120);
    let before = (rig.timeout_of(FOLLOWS), rig.timeout_of(OWN));
    assert_eq!(before.1, 500);
    assert_ne!(before.0, 120, "the task must differ from the config");

    ensure_task_queue_runtime_hooks(&rig.state);
    assert_eq!((rig.timeout_of(FOLLOWS), rig.timeout_of(OWN)), before);

    // The second call does nothing, whatever the config says by now.
    ensure_task_queue_runtime_hooks(&rig.state);
    assert_eq!((rig.timeout_of(FOLLOWS), rig.timeout_of(OWN)), before);

    // The setting of the registration is the baseline: the same value later is no change.
    rig.set_countdown(120);
    assert_eq!((rig.timeout_of(FOLLOWS), rig.timeout_of(OWN)), before);
}

#[test]
fn a_changed_setting_reaches_the_task_that_follows_the_config_and_no_other() {
    let rig = Rig::new(120);
    ensure_task_queue_runtime_hooks(&rig.state);

    rig.set_countdown(90);

    assert_eq!(rig.timeout_of(FOLLOWS), 90);
    assert_eq!(rig.timeout_of(OWN), 500, "a countdown that was named stays");
}
