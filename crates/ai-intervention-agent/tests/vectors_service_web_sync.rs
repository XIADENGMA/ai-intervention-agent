//! `contract/vectors/service_web_sync.json`: what a change of the config does to a running Web
//! UI, and what `update_content` does to the single task.
//!
//! The recorder ran the callbacks of `web_ui_config_sync.py` on a real queue and a real config
//! file, and `update_content` on the fields it changes. It recorded the state after each step and
//! the log lines of each module. Here the same steps run on the Rust state, through a real
//! `ConfigManager` that looks at the file once per step, as its watcher does every two seconds.
//! The debounce of the `config_changed` event runs on its own, at the times of a script.

use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, UNIX_EPOCH};

use ai_intervention_agent::clock::{Clock, ManualClock};
use ai_intervention_agent::config::env::MapEnv;
use ai_intervention_agent::config::paths::{PathContext, Platform};
use ai_intervention_agent::config::timers::ManualTimers;
use ai_intervention_agent::config::{ConfigHandle, ConfigManager};
use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::tasks::{DEFAULT_MAX_TASKS, NewTask, TaskQueue};
use ai_intervention_agent::web::AppState;
use ai_intervention_agent::web::config_sync::{self, ChangedEvent};
use ai_intervention_agent::web::hosts::FixedCards;
use ai_intervention_agent::web::single_task::{Seed, SingleTask, SingleTaskState};
use ai_intervention_agent::web::sse::bus::EventBus;
use ai_intervention_agent::web::state::WebSettings;
use aiia_contract::vectors::{self, Replay};
use serde_json::{Map, Value, json};
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};

const BASE_SECONDS: u64 = 1_700_000_000;

fn load() -> Value {
    vectors::load("service_web_sync").expect("load the service_web_sync vectors")
}

fn list<'a>(data: &'a Value, key: &str) -> &'a [Value] {
    data[key].as_array().expect("a list of cases")
}

/// The log lines of one module, as `[level, message]`. The level has the name that Python's
/// `logging` gives it.
#[derive(Clone)]
struct Lines {
    module: &'static str,
    seen: Arc<Mutex<Vec<Value>>>,
}

#[derive(Default)]
struct Message(String);

impl Visit for Message {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.0 = format!("{value:?}");
        }
    }
}

impl Lines {
    fn of(module: &'static str) -> Self {
        Self {
            module,
            seen: Arc::default(),
        }
    }

    /// The lines since the last call.
    fn take(&self) -> Vec<Value> {
        std::mem::take(&mut *self.seen.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl<S: Subscriber> Layer<S> for Lines {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        if event.metadata().target() != self.module {
            return;
        }
        let level = match *event.metadata().level() {
            Level::ERROR => "ERROR",
            Level::WARN => "WARNING",
            Level::INFO => "INFO",
            Level::DEBUG => "DEBUG",
            Level::TRACE => "TRACE",
        };
        let mut message = Message::default();
        event.record(&mut message);
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(json!([level, message.0]));
    }
}

fn replay_changes(ticks: &Value) -> Value {
    let clock = Arc::new(ManualClock::new(1_800_000_000.0));
    let events = EventBus::new(clock.clone());
    let changed = ChangedEvent::new(events.clone(), clock.clone());
    let lines = Lines::of("ai_intervention_agent::web::config_sync");
    let subscriber = tracing_subscriber::registry().with(lines.clone());

    let (emitted, logs) = tracing::subscriber::with_default(subscriber, || {
        // Every time is a whole number of 1/1024 seconds after 1000, so the sums are exact.
        let mut now = 0.0;
        let mut emitted = Vec::new();
        let mut logs = Vec::new();
        for tick in ticks.as_array().expect("a list of times") {
            let at = 1000.0 + tick.as_f64().expect("a number") / 1024.0;
            clock.advance(at - now);
            now = at;
            assert_eq!(clock.monotonic_seconds(), at);
            let before = events.latest_event_id();
            changed.emit();
            emitted.push(events.latest_event_id() > before);
            logs.push(lines.take());
        }
        (emitted, logs)
    });
    let ring: Vec<Value> = events
        .history_snapshot()
        .iter()
        .map(|event| json!([event.id, event.event_type, event.serialized]))
        .collect();
    json!({ "emitted": emitted, "logs": logs, "ring": ring })
}

#[test]
fn the_config_changed_event_is_debounced_and_logged_as_python_does() {
    let data = load();
    let mut replay = Replay::new();
    for case in list(&data, "changes") {
        replay.check(
            "_emit_config_changed_to_sse_bus",
            &case["input"],
            &replay_changes(&case["input"]),
            &case["output"],
        );
    }
    replay.finish("service_web_sync changes");
}

/// Write a config file and give it a modification time by hand, so no step depends on the speed
/// of the file system.
fn write_at(path: &Path, text: &str, step: u64) {
    fs::write(path, text).expect("write the config");
    let file = fs::OpenOptions::new()
        .write(true)
        .open(path)
        .expect("open the config");
    file.set_modified(UNIX_EPOCH + Duration::from_secs(BASE_SECONDS + step * 10))
        .expect("set the modification time");
}

/// The countdown of every task, in the order of the ids.
fn countdowns(state: &AppState) -> Value {
    let mut found: Vec<(String, i64)> = state
        .tasks
        .get_all_tasks()
        .iter()
        .map(|task| (task.task_id.clone(), task.auto_resubmit_timeout))
        .collect();
    found.sort();
    json!(found)
}

fn state_of(case: &Value, handle: Arc<ConfigHandle>, clock: &Arc<ManualClock>) -> AppState {
    let tasks = Arc::new(TaskQueue::new(DEFAULT_MAX_TASKS, None, clock.clone()));
    for item in case["queue"].as_array().expect("a queue") {
        tasks
            .add_task(NewTask {
                auto_resubmit_timeout: item["timeout"].as_i64().expect("a countdown"),
                auto_resubmit_timeout_explicit: item["explicit"].as_bool().expect("a flag"),
                ..NewTask::new(item["id"].as_str().expect("an id"), "prompt")
            })
            .expect("room for the task");
    }
    let state = AppState::with_parts(
        "127.0.0.1".to_owned(),
        8081,
        handle,
        WebSettings::default(),
        clock.clone(),
        Arc::new(FixedCards::default()),
        tasks,
        Arc::new(NotificationManager::new(
            SettingsHandle::default(),
            clock.clone(),
            None,
        )),
    );
    {
        let mut single = state.single_task.lock();
        single.auto_resubmit_timeout = case["single"]["timeout"].as_i64().expect("a countdown");
        single.timeout_explicit = case["single"]["explicit"].as_bool().expect("a flag");
    }
    state
}

fn replay_apply(case: &Value) -> Value {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("config.toml");
    write_at(&path, case["initial"].as_str().expect("config text"), 0);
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
    let state = state_of(case, ConfigHandle::with_manager(manager.clone()), &clock);

    let lines = Lines::of("ai_intervention_agent::web::config_sync");
    let subscriber = tracing_subscriber::registry().with(lines.clone());
    let got = tracing::subscriber::with_default(subscriber, || {
        config_sync::ensure_base_config_runtime_hooks(&state);
        config_sync::ensure_task_queue_runtime_hooks(&state);
        let registered = lines.take();
        let before = json!({
            "tasks": countdowns(&state),
            "single": state.single_task.lock().auto_resubmit_timeout,
        });

        let mut steps = Vec::new();
        for (number, text) in case["steps"].as_array().expect("steps").iter().enumerate() {
            write_at(
                &path,
                text.as_str().expect("config text"),
                number as u64 + 1,
            );
            clock.advance(10.0);
            assert!(manager.poll_config_file(), "step {number} changed the file");
            steps.push(json!({
                "tasks": countdowns(&state),
                "single": state.single_task.lock().auto_resubmit_timeout,
                "logs": lines.take(),
            }));
        }
        json!({ "registered": registered, "before": before, "steps": steps })
    });
    manager.shutdown();
    got
}

#[test]
fn a_change_of_the_config_reaches_the_tasks_and_the_log_as_it_does_in_python() {
    let data = load();
    let mut replay = Replay::new();
    for case in list(&data, "applies") {
        replay.check(
            "web_ui_config_sync callbacks",
            &case["input"],
            &replay_apply(&case["input"]),
            &case["output"],
        );
    }
    replay.finish("service_web_sync applies");
}

fn replay_update(case: &Value) -> Value {
    let initial = &case["initial"];
    let single = SingleTask::new(SingleTaskState::from(&Seed {
        prompt: initial["prompt"].as_str().expect("text").to_owned(),
        options: strings(&initial["options"]),
        task_id: None,
        auto_resubmit_timeout: 240,
    }));
    // The recorder set the fields that `update_content` must not touch, or must reset.
    {
        let mut fields = single.lock();
        fields.options_defaults = vec![true, false];
        fields.task_id = Some("old-id".to_owned());
        fields.auto_resubmit_timeout = 99;
        let mut answer = Map::new();
        answer.insert("user_input".to_owned(), json!("kept"));
        fields.feedback_result = Some(answer);
    }

    let lines = Lines::of("ai_intervention_agent::web::single_task");
    let subscriber = tracing_subscriber::registry().with(lines.clone());
    let steps = tracing::subscriber::with_default(subscriber, || {
        let mut steps = Vec::new();
        for item in case["steps"].as_array().expect("steps") {
            let options = match &item["options"] {
                Value::Null => None,
                found => Some(strings(found)),
            };
            single.update_content(
                item["prompt"].as_str().expect("text"),
                options,
                item["task_id"].as_str().map(str::to_owned),
            );
            let fields = single.lock();
            steps.push(json!({
                "fields": {
                    "prompt": fields.prompt,
                    "options": fields.options,
                    "options_defaults": fields.options_defaults,
                    "task_id": fields.task_id,
                    "has_content": fields.has_content,
                    "auto_resubmit_timeout": fields.auto_resubmit_timeout,
                    "feedback_result": fields.feedback_result,
                },
                "logs": lines.take(),
            }));
        }
        steps
    });
    json!(steps)
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .expect("a list")
        .iter()
        .map(|item| item.as_str().expect("text").to_owned())
        .collect()
}

#[test]
fn update_content_changes_the_fields_and_writes_the_log_line_that_python_does() {
    let data = load();
    let mut replay = Replay::new();
    for case in list(&data, "updates") {
        replay.check(
            "WebFeedbackUI.update_content",
            &case["input"],
            &replay_update(&case["input"]),
            &case["output"],
        );
    }
    replay.finish("service_web_sync updates");
}
