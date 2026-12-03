//! A change of the config file reaches the parts of a running Web UI.
//!
//! The callbacks hang on the config manager, or on the handle when it has no manager. A test
//! edits the file, gives it a newer modification time by hand and asks the manager to look once,
//! as its watcher does every two seconds. `vectors_service_web_sync` proves the callbacks and
//! the debounce window against Python. These tests prove that the pieces are wired: what one
//! change does to the event bus, to the open tasks and to the single task, with a manager and
//! without.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::env::MapEnv;
use ai_intervention_agent::config::paths::{PathContext, Platform};
use ai_intervention_agent::config::timers::ManualTimers;
use ai_intervention_agent::config::{Config, ConfigHandle, ConfigManager};
use ai_intervention_agent::constants::{AUTO_RESUBMIT_TIMEOUT_MAX, AUTO_RESUBMIT_TIMEOUT_MIN};
use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::tasks::{DEFAULT_MAX_TASKS, NewTask, TaskQueue};
use ai_intervention_agent::web::config_sync::{
    default_auto_resubmit_timeout, ensure_base_config_runtime_hooks,
    ensure_task_queue_runtime_hooks,
};
use ai_intervention_agent::web::hosts::FixedCards;
use ai_intervention_agent::web::state::WebSettings;
use ai_intervention_agent::web::{AppState, single_task};
use serde_json::{Value, json};

const BASE_SECONDS: u64 = 1_700_000_000;
const HINT: &str = "The config file changed. Refresh the page to see the latest content.";

/// A config file with this port and this countdown.
fn config_text(port: u16, countdown: i64) -> String {
    format!("[web_ui]\nport = {port}\n\n[feedback]\nfrontend_countdown = {countdown}\n")
}

/// Write a config file and give it a modification time by hand. Each edit gets a time ten
/// seconds after the one before, so no test depends on the speed of the file system.
fn write_at(path: &Path, text: &str, step: u64) {
    fs::write(path, text).expect("write the config");
    let file = fs::OpenOptions::new()
        .write(true)
        .open(path)
        .expect("open the config");
    file.set_modified(UNIX_EPOCH + Duration::from_secs(BASE_SECONDS + step * 10))
        .expect("set the modification time");
}

/// A Web UI state on a config file, with the manager that watches the file and one clock for
/// the manager and the state.
struct Rig {
    _dir: tempfile::TempDir,
    path: PathBuf,
    clock: Arc<ManualClock>,
    manager: ConfigManager,
    state: AppState,
    edits: u64,
}

impl Rig {
    fn new(text: &str) -> Self {
        let dir = tempfile::Builder::new()
            .prefix("aiia-config-sync-")
            .tempdir()
            .expect("temp dir");
        let path = dir.path().join("config.toml");
        write_at(&path, text, 0);
        let env = MapEnv::default();
        let ctx = PathContext {
            platform: Platform::current(),
            env: &env,
            cwd: std::env::current_dir().ok(),
            exe: std::env::current_exe().ok(),
        };
        let clock = Arc::new(ManualClock::new(1_800_000_000.0));
        let manager = ConfigManager::open_in(
            &path.to_string_lossy(),
            &ctx,
            clock.clone(),
            Arc::new(ManualTimers::new()),
        );
        let state = state_on(ConfigHandle::with_manager(manager.clone()), clock.clone());
        Self {
            _dir: dir,
            path,
            clock,
            manager,
            state,
            edits: 0,
        }
    }

    /// Someone else edits the file, and the manager takes its next look. Returns whether the
    /// look found a change.
    fn edit(&mut self, text: &str) -> bool {
        self.edits += 1;
        write_at(&self.path, text, self.edits);
        self.manager.poll_config_file()
    }

    fn add_task(&self, new: NewTask) {
        self.state.tasks.add_task(new).expect("room for the task");
    }

    fn timeout_of(&self, task_id: &str) -> i64 {
        self.state
            .tasks
            .get_task(task_id)
            .expect("the task is there")
            .auto_resubmit_timeout
    }

    /// The payloads of the `config_changed` events that the bus holds, oldest first.
    fn changed_events(&self) -> Vec<Value> {
        self.state
            .events
            .history_snapshot()
            .iter()
            .filter(|event| event.event_type == "config_changed")
            .map(|event| serde_json::from_str(&event.serialized).expect("JSON payload"))
            .collect()
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.manager.shutdown();
    }
}

fn state_on(config: Arc<ConfigHandle>, clock: Arc<ManualClock>) -> AppState {
    AppState::with_parts(
        "127.0.0.1".to_owned(),
        8081,
        config,
        WebSettings::default(),
        clock.clone(),
        Arc::new(FixedCards::default()),
        Arc::new(TaskQueue::new(DEFAULT_MAX_TASKS, None, clock.clone())),
        Arc::new(NotificationManager::new(
            SettingsHandle::default(),
            clock,
            None,
        )),
    )
}

fn changed_payload() -> Value {
    json!({ "reason": "config_file_modified", "hint": HINT })
}

#[test]
fn a_change_of_the_file_sends_one_config_changed_event() {
    let mut rig = Rig::new(&config_text(8080, 240));
    ensure_base_config_runtime_hooks(&rig.state);
    assert_eq!(rig.changed_events(), Vec::<Value>::new());

    assert!(rig.edit(&config_text(8081, 240)));
    assert_eq!(rig.changed_events(), [changed_payload()]);
}

#[test]
fn a_second_change_inside_a_quarter_second_sends_no_event() {
    let mut rig = Rig::new(&config_text(8080, 240));
    ensure_base_config_runtime_hooks(&rig.state);

    // The clock starts at zero, so the first event goes out at once.
    assert!(rig.edit(&config_text(8081, 240)));
    rig.clock.advance(0.125);
    assert!(rig.edit(&config_text(8082, 240)));
    assert_eq!(rig.changed_events().len(), 1, "inside the window");

    rig.clock.advance(0.125);
    assert!(rig.edit(&config_text(8083, 240)));
    assert_eq!(
        rig.changed_events().len(),
        2,
        "a quarter second after the first"
    );
}

#[test]
fn a_new_countdown_reaches_the_open_tasks_that_took_the_default() {
    let mut rig = Rig::new(&config_text(8080, 240));
    rig.add_task(NewTask::new("took-the-default", "one"));
    rig.add_task(NewTask {
        auto_resubmit_timeout: 90,
        auto_resubmit_timeout_explicit: true,
        ..NewTask::new("was-given-one", "two")
    });
    ensure_task_queue_runtime_hooks(&rig.state);

    assert!(rig.edit(&config_text(8080, 100)));
    assert_eq!(rig.timeout_of("took-the-default"), 100);
    assert_eq!(rig.timeout_of("was-given-one"), 90);
}

#[test]
fn registering_changes_no_task() {
    let rig = Rig::new(&config_text(8080, 100));
    rig.add_task(NewTask {
        auto_resubmit_timeout: 77,
        ..NewTask::new("older", "one")
    });

    ensure_task_queue_runtime_hooks(&rig.state);
    assert_eq!(rig.timeout_of("older"), 77);
}

#[test]
fn a_change_of_another_key_leaves_the_countdowns_alone() {
    let mut rig = Rig::new(&config_text(8080, 240));
    rig.add_task(NewTask::new("task", "one"));
    ensure_task_queue_runtime_hooks(&rig.state);
    // Something else gave the task a countdown by hand. Only a new config value may undo that.
    rig.state.tasks.update_auto_resubmit_timeout_for_all(99);

    assert!(rig.edit(&config_text(9000, 240)));
    assert_eq!(
        rig.timeout_of("task"),
        99,
        "the countdown of the file did not change"
    );

    assert!(rig.edit(&config_text(9000, 100)));
    assert_eq!(rig.timeout_of("task"), 100);

    assert!(rig.edit(&config_text(9000, 240)));
    assert_eq!(
        rig.timeout_of("task"),
        240,
        "back to the first value is a change"
    );
}

#[test]
fn the_older_key_of_the_countdown_counts_when_the_new_one_is_missing() {
    let mut rig = Rig::new("[feedback]\nauto_resubmit_timeout = 240\n");
    rig.add_task(NewTask::new("task", "one"));
    ensure_task_queue_runtime_hooks(&rig.state);

    assert!(rig.edit("[feedback]\nauto_resubmit_timeout = 120\n"));
    assert_eq!(rig.timeout_of("task"), 120);
}

#[test]
fn a_countdown_out_of_range_is_held_inside_the_range() {
    let mut rig = Rig::new(&config_text(8080, 240));
    rig.add_task(NewTask::new("task", "one"));
    ensure_task_queue_runtime_hooks(&rig.state);

    assert!(rig.edit(&config_text(8080, AUTO_RESUBMIT_TIMEOUT_MIN - 5)));
    assert_eq!(rig.timeout_of("task"), AUTO_RESUBMIT_TIMEOUT_MIN);
    assert!(rig.edit(&config_text(8080, AUTO_RESUBMIT_TIMEOUT_MAX * 100)));
    assert_eq!(rig.timeout_of("task"), AUTO_RESUBMIT_TIMEOUT_MAX);
    assert!(rig.edit(&config_text(8080, 0)));
    assert_eq!(rig.timeout_of("task"), 0, "zero turns the countdown off");
}

#[test]
fn the_single_task_follows_the_countdown_unless_it_was_given_one() {
    let mut rig = Rig::new(&config_text(8080, 240));
    ensure_task_queue_runtime_hooks(&rig.state);
    let single = Arc::clone(&rig.state.single_task);

    assert!(rig.edit(&config_text(8080, 100)));
    assert_eq!(single.lock().auto_resubmit_timeout, 100);

    single.lock().timeout_explicit = true;
    assert!(rig.edit(&config_text(8080, 150)));
    assert_eq!(single.lock().auto_resubmit_timeout, 100);
}

#[test]
fn a_handle_without_a_manager_runs_both_callbacks_inside_the_change() {
    let clock = Arc::new(ManualClock::new(1_800_000_000.0));
    let handle = Arc::new(ConfigHandle::new(Config::default()));
    let state = state_on(Arc::clone(&handle), clock);
    state
        .tasks
        .add_task(NewTask::new("task", "one"))
        .expect("room for the task");
    ensure_base_config_runtime_hooks(&state);
    ensure_task_queue_runtime_hooks(&state);
    assert_eq!(state.events.latest_event_id(), 0);

    let mut config = Config::clone(&handle.snapshot());
    config.feedback.frontend_countdown = 100;
    handle.replace(config);

    // No look and no wait: the change itself ran the callbacks.
    assert_eq!(
        state
            .tasks
            .get_task("task")
            .map(|task| task.auto_resubmit_timeout),
        Some(100)
    );
    assert_eq!(state.single_task.lock().auto_resubmit_timeout, 100);
    assert_eq!(state.events.latest_event_id(), 1);
}

#[test]
fn a_handle_without_a_manager_runs_the_callbacks_for_an_update_too() {
    let clock = Arc::new(ManualClock::new(1_800_000_000.0));
    let handle = Arc::new(ConfigHandle::new(Config::default()));
    let state = state_on(Arc::clone(&handle), clock);
    state
        .tasks
        .add_task(NewTask::new("task", "one"))
        .expect("room for the task");
    ensure_task_queue_runtime_hooks(&state);

    let mut change = serde_json::Map::new();
    change.insert("frontend_countdown".to_owned(), json!(50));
    handle.update("feedback", &change).expect("updated");

    assert_eq!(
        state
            .tasks
            .get_task("task")
            .map(|task| task.auto_resubmit_timeout),
        Some(50)
    );
}

#[test]
fn the_countdown_follows_the_file_only_after_the_first_read_of_the_config_page() {
    let mut rig = Rig::new(&config_text(8080, 240));
    rig.add_task(NewTask::new("task", "one"));
    ensure_base_config_runtime_hooks(&rig.state);

    assert!(rig.edit(&config_text(8080, 100)));
    assert_eq!(
        rig.timeout_of("task"),
        240,
        "nothing carries the countdown yet"
    );

    // The page is read now. The file says 100, which is the setting that counts as applied.
    ensure_task_queue_runtime_hooks(&rig.state);
    assert_eq!(rig.timeout_of("task"), 240);
    assert!(rig.edit(&config_text(8080, 120)));
    assert_eq!(rig.timeout_of("task"), 120);
}

#[test]
fn the_hooks_register_once_however_often_they_are_asked_for() {
    let mut rig = Rig::new(&config_text(8080, 240));
    rig.add_task(NewTask::new("task", "one"));
    for _ in 0..3 {
        ensure_base_config_runtime_hooks(&rig.state);
        ensure_task_queue_runtime_hooks(&rig.state);
    }

    assert!(rig.edit(&config_text(8080, 100)));
    assert_eq!(rig.changed_events().len(), 1, "one change, one event");
    assert_eq!(rig.timeout_of("task"), 100);
}

#[test]
fn a_handle_without_a_manager_gives_the_countdown_of_its_snapshot_held_between_the_limits() {
    let cases = [
        (77, 77),
        (0, 0),
        (-3, 0),
        (AUTO_RESUBMIT_TIMEOUT_MIN - 5, AUTO_RESUBMIT_TIMEOUT_MIN),
        (AUTO_RESUBMIT_TIMEOUT_MAX * 10, AUTO_RESUBMIT_TIMEOUT_MAX),
    ];
    for (setting, want) in cases {
        let mut config = Config::default();
        config.feedback.frontend_countdown = setting;
        assert_eq!(
            default_auto_resubmit_timeout(&ConfigHandle::new(config)),
            want,
            "{setting}"
        );
    }
}

#[test]
fn a_handle_with_a_manager_gives_the_countdown_of_the_file_held_between_the_limits() {
    let cases = [
        (77, 77),
        (0, 0),
        (AUTO_RESUBMIT_TIMEOUT_MIN - 5, AUTO_RESUBMIT_TIMEOUT_MIN),
        (AUTO_RESUBMIT_TIMEOUT_MAX * 10, AUTO_RESUBMIT_TIMEOUT_MAX),
    ];
    for (setting, want) in cases {
        let rig = Rig::new(&config_text(8080, setting));
        assert_eq!(
            default_auto_resubmit_timeout(&rig.state.config),
            want,
            "{setting}"
        );
    }
}

#[test]
fn the_single_task_of_a_new_state_has_the_countdown_of_its_seed() {
    let clock = Arc::new(ManualClock::new(1_800_000_000.0));
    let state = AppState::with_parts(
        "127.0.0.1".to_owned(),
        8081,
        Arc::new(ConfigHandle::new(Config::default())),
        WebSettings {
            seed: single_task::Seed {
                auto_resubmit_timeout: 77,
                ..single_task::Seed::default()
            },
            ..WebSettings::default()
        },
        clock.clone(),
        Arc::new(FixedCards::default()),
        Arc::new(TaskQueue::new(DEFAULT_MAX_TASKS, None, clock.clone())),
        Arc::new(NotificationManager::new(
            SettingsHandle::default(),
            clock,
            None,
        )),
    );
    assert_eq!(state.single_task.lock().auto_resubmit_timeout, 77);
}
