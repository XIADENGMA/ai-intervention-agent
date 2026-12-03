//! Replays `contract/vectors/routes_language_file.json`, recorded from `POST /api/update-language`
//! of the Python Web UI on a real config file.
//!
//! A case is the bytes of a file and a list of steps: requests, a change of the language in
//! memory, a save, a rewrite of the file and a reload. The replay runs them on a manager over the
//! same bytes, with timers that the test holds, and compares what each step shows: the answer,
//! the language in memory, whether the file changed and what a parser finds in it.
//!
//! Two tests that need no recording follow. They name the Python tests that they lock.

use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::env::MapEnv;
use ai_intervention_agent::config::paths::{PathContext, Platform};
use ai_intervention_agent::config::timers::{Job, ManualTimers, TimerHandle, Timers};
use ai_intervention_agent::config::{ConfigHandle, ConfigManager};
use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::tasks::{DEFAULT_MAX_TASKS, TaskQueue};
use ai_intervention_agent::web::hosts::FixedCards;
use ai_intervention_agent::web::state::WebSettings;
use ai_intervention_agent::web::{self, AppState};
use aiia_contract::vectors::{self, Replay};
use axum::Router;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use routes_support::post;
use serde_json::{Map, Value, json};
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};

mod routes_support;

const URL: &str = "/api/update-language";

const START: f64 = 1_700_000_000.5;

/// Longer than one minute, so that no rate limit holds back the next request.
const WINDOW: f64 = 61.0;

/// What the route logs when the change stays in memory. Python says it in Chinese. The log text
/// is no part of the contract, so the replay compares the fact that a warning came.
const MEMORY_ONLY: &str = "in memory only";

/// The warnings of the thread, as text.
#[derive(Clone, Default)]
struct Warnings(Arc<Mutex<Vec<String>>>);

struct Capture(Warnings);

#[derive(Default)]
struct Message(String);

impl Visit for Message {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            let _ = write!(self.0, "{value:?}");
        }
    }
}

impl<S: Subscriber> Layer<S> for Capture {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        if *event.metadata().level() != Level::WARN {
            return;
        }
        let mut message = Message::default();
        event.record(&mut message);
        if let Ok(mut lines) = self.0.0.lock() {
            lines.push(message.0);
        }
    }
}

impl Warnings {
    /// Captures the events of this thread until the guard goes out of scope. The route runs on
    /// the thread of the test, which has no other threads for its async part.
    fn capture(&self) -> tracing::subscriber::DefaultGuard {
        let subscriber = tracing_subscriber::registry().with(Capture(self.clone()));
        tracing::subscriber::set_default(subscriber)
    }

    fn said(&self, part: &str) -> bool {
        self.0
            .lock()
            .map(|lines| lines.iter().any(|line| line.contains(part)))
            .unwrap_or(false)
    }
}

/// Timers that cannot start, as a process that is out of threads.
struct NoTimers;

impl Timers for NoTimers {
    fn after(&self, _delay: Duration, _job: Job) -> io::Result<TimerHandle> {
        Err(io::Error::other("simulated thread failure"))
    }
}

struct Run {
    app: Router,
    handle: Arc<ConfigHandle>,
    clock: Arc<ManualClock>,
    path: PathBuf,
    _dir: tempfile::TempDir,
}

impl Run {
    /// A Web UI on a config file with these bytes.
    fn open(content: &[u8], timers: Arc<dyn Timers>) -> Self {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = dir.path().join("config.toml");
        fs::write(&path, content).expect("write the config file");
        let env = MapEnv::default();
        let ctx = PathContext {
            platform: Platform::current(),
            env: &env,
            cwd: std::env::current_dir().ok(),
            exe: std::env::current_exe().ok(),
        };
        let clock = Arc::new(ManualClock::new(START));
        let manager = ConfigManager::open_in(&path.to_string_lossy(), &ctx, clock.clone(), timers);
        let handle = ConfigHandle::with_manager(manager);
        let state = AppState::with_parts(
            "127.0.0.1".to_owned(),
            routes_support::PORT,
            Arc::clone(&handle),
            WebSettings::default(),
            clock.clone(),
            Arc::new(FixedCards::default()),
            Arc::new(TaskQueue::new(DEFAULT_MAX_TASKS, None, clock.clone())),
            Arc::new(NotificationManager::new(
                SettingsHandle::default(),
                clock.clone(),
                None,
            )),
        );
        Self {
            app: web::app(state),
            handle,
            clock,
            path,
            _dir: dir,
        }
    }

    fn manager(&self) -> &ConfigManager {
        self.handle.manager().expect("a manager")
    }

    /// What the manager holds in memory.
    fn language(&self) -> Value {
        self.manager()
            .get_section("web_ui")
            .get("language")
            .cloned()
            .unwrap_or(Value::Null)
    }

    /// The language that a parser finds in the file, or null when it cannot be parsed.
    fn file_language(bytes: &[u8]) -> Value {
        let Ok(text) = std::str::from_utf8(bytes) else {
            return Value::Null;
        };
        let Ok(document) = text.parse::<toml_edit::DocumentMut>() else {
            return Value::Null;
        };
        document
            .get("web_ui")
            .and_then(|section| section.get("language"))
            .and_then(toml_edit::Item::as_str)
            .map_or(Value::Null, |language| json!(language))
    }

    async fn post(&self, step: &Value) -> Value {
        let (content_type, body) = if step["empty"] == json!(true) {
            (None, Vec::new())
        } else {
            let body = serde_json::to_vec(&step["json"]).expect("a body");
            (Some("application/json"), body)
        };
        let warnings = Warnings::default();
        let answer = {
            let _guard = warnings.capture();
            post(&self.app, URL, content_type, None, body).await
        };
        self.clock.advance(WINDOW);
        json!({
            "status": answer.status,
            "text": answer.text,
            "language": self.language(),
            "warned": warnings.said(MEMORY_ONLY),
        })
    }

    async fn step(&self, step: &Value) -> Value {
        match step["op"].as_str().expect("an op") {
            "post" => self.post(step).await,
            "set_language" => {
                let mut change = Map::new();
                change.insert("language".to_owned(), step["value"].clone());
                self.handle
                    .update("web_ui", &change)
                    .expect("change the language in memory");
                json!({"language": self.language()})
            }
            "save" => {
                let before = fs::read(&self.path).expect("read the file");
                self.manager().force_save().expect("save");
                let after = fs::read(&self.path).expect("read the file");
                json!({
                    "file_changed": before != after,
                    "file_language": Self::file_language(&after),
                })
            }
            "write" => {
                let bytes = B64
                    .decode(step["b64"].as_str().expect("bytes"))
                    .expect("base64");
                fs::write(&self.path, bytes).expect("write the file");
                json!({})
            }
            "reload" => {
                self.handle.reload();
                json!({"language": self.language()})
            }
            other => panic!("unknown step {other}"),
        }
    }
}

#[tokio::test]
async fn the_route_answers_and_the_file_stays_as_python_shows() {
    let data = vectors::load("routes_language_file").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["cases"].as_array().expect("cases") {
        let input = &case["in"];
        let bytes = B64
            .decode(input["file_b64"].as_str().expect("file bytes"))
            .expect("base64");
        let run = Run::open(&bytes, Arc::new(ManualTimers::new()));
        let mut got = Vec::new();
        for step in input["steps"].as_array().expect("steps") {
            got.push(run.step(step).await);
        }
        replay.check(
            "update-language on a file",
            input,
            &Value::Array(got),
            &case["out"],
        );
    }
    replay.finish("routes_language_file");
}

/// Locks `test_a_manager_that_fails_is_a_failure_not_a_note` of the r1069 file and
/// `test_config_manager_exception_returns_500` of `test_web_ui_update_language.py`. Python makes
/// `update_section` raise. Rust gets the same failure from a manager that cannot start the timer
/// of its delayed save.
#[tokio::test]
async fn a_manager_that_fails_is_a_failure_and_not_a_note() {
    let run = Run::open(b"[web_ui]\nport = 18792\n", Arc::new(NoTimers));
    let step = json!({"op": "post", "json": {"language": "zh-CN"}});
    let got = run.post(&step).await;
    assert_eq!(got["status"], 500);
    let text = got["text"].as_str().expect("a text");
    let answer: Value = serde_json::from_str(text).expect("a JSON answer");
    assert_eq!(
        answer,
        json!({"status": "error", "message": "Update failed"})
    );
    assert!(
        !text.contains("simulated") && !text.contains("persisted"),
        "{text}"
    );
}
