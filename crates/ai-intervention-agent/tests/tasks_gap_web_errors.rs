//! The answers of a route that failed, and the lines that it logs.
//!
//! A `500` carries a fixed text and never the text of the failure. The cause goes to the log. A
//! conflict (`409`) is a warning and not an error. Each test breaks one part that the route
//! needs, a clock or a callback, with a text that a client must never read.
//!
//! Locks `tests/test_500_answers_do_not_carry_the_exception_r859.py` (`TestLoopsRoute` and
//! `TestUpdateLanguageRoute`) and
//! `tests/test_normal_outcomes_are_not_errors_r935.py::test_a_refused_task_is_a_warning_not_an_error`.
//! The Python tests that read the source for `str(e)` (`TestTheRuleItself`, the two source tests at
//! the end of the file) have no counterpart. The causes here are real failures of a clock and of a
//! lock, and the tests read what the client and the log got.

mod tasks_gap_support;

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use ai_intervention_agent::clock::{Clock, ManualClock};
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::i18n::{SUPPORTED_LANGS, get_locale_message};
use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::tasks::{DEFAULT_MAX_TASKS, TaskQueue};
use ai_intervention_agent::web::hosts::FixedCards;
use ai_intervention_agent::web::state::WebSettings;
use ai_intervention_agent::web::{self, AppState};
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::Request;
use serde_json::{Value, json};
use tasks_gap_support::{capture_logs, lines_about};
use tower::ServiceExt;
use tracing::Level;

const SECRET: &str =
    "[Errno 13] Permission denied: '/Users/someone/.config/ai-intervention-agent/c.toml'";
const NOW: f64 = 1_700_000_000.0;

/// The body of every read route that failed.
fn fixed_failure() -> Value {
    json!({"success": false, "error": "服务器内部错误"})
}

/// A clock that fails when a test says so, with a text that must stay in the log.
struct Failing {
    inner: ManualClock,
    unix_reads: AtomicUsize,
    unix_fails_at: AtomicUsize,
    monotonic_fails: AtomicBool,
}

impl Failing {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            inner: ManualClock::new(NOW),
            unix_reads: AtomicUsize::new(0),
            unix_fails_at: AtomicUsize::new(0),
            monotonic_fails: AtomicBool::new(false),
        })
    }

    fn unix_reads(&self) -> usize {
        self.unix_reads.load(Ordering::SeqCst)
    }

    /// The read with this number since the clock was made fails.
    fn fail_unix_read(&self, number: usize) {
        self.unix_fails_at.store(number, Ordering::SeqCst);
    }

    fn fail_monotonic_reads(&self) {
        self.monotonic_fails.store(true, Ordering::SeqCst);
    }
}

impl Clock for Failing {
    fn unix_seconds(&self) -> f64 {
        let number = self.unix_reads.fetch_add(1, Ordering::SeqCst) + 1;
        assert!(
            self.unix_fails_at.load(Ordering::SeqCst) != number,
            "{SECRET}"
        );
        self.inner.unix_seconds()
    }

    fn monotonic_seconds(&self) -> f64 {
        assert!(!self.monotonic_fails.load(Ordering::SeqCst), "{SECRET}");
        self.inner.monotonic_seconds()
    }
}

fn app_on(clock: &Arc<Failing>, config: Config) -> (Router, Arc<ConfigHandle>) {
    let config = Arc::new(ConfigHandle::new(config));
    let queue_clock: Arc<dyn Clock> = clock.clone();
    let state = AppState::with_parts(
        "127.0.0.1".to_owned(),
        8081,
        Arc::clone(&config),
        WebSettings::default(),
        Arc::clone(&queue_clock),
        Arc::new(FixedCards::default()),
        Arc::new(TaskQueue::new(
            DEFAULT_MAX_TASKS,
            None,
            Arc::clone(&queue_clock),
        )),
        Arc::new(NotificationManager::new(
            SettingsHandle::default(),
            queue_clock,
            None,
        )),
    );
    (web::app(state), config)
}

struct Reply {
    status: u16,
    body: String,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }

    /// Nothing of the failure may reach the client.
    fn keeps_the_cause_away(&self) {
        assert!(!self.body.contains("Permission denied"), "{}", self.body);
        assert!(!self.body.contains("/Users/"), "{}", self.body);
    }
}

async fn send(app: &Router, method: &str, path: &str, body: Option<Value>) -> Reply {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header("host", "127.0.0.1:8081")
        .header("content-type", "application/json")
        .header("content-length", payload.len().to_string())
        .body(Body::from(payload))
        .expect("request");
    request
        .extensions_mut()
        .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50_000))));
    let response = app.clone().oneshot(request).await.expect("served");
    let status = response.status().as_u16();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.expect("body");
    Reply {
        status,
        body: String::from_utf8_lossy(&bytes).into_owned(),
    }
}

/// Makes the last read of the wall clock in the next `GET /api/loops` fail. The handler reads it
/// last. Two requests that work show how many reads one request makes once the app is warm.
async fn fail_the_next_loop_view(app: &Router, clock: &Failing) {
    let mut reads = Vec::new();
    for _ in 0..2 {
        assert_eq!(send(app, "GET", "/api/loops", None).await.status, 200);
        reads.push(clock.unix_reads());
    }
    clock.fail_unix_read(reads[1] + (reads[1] - reads[0]));
}

/// The lines that hold the secret, at the level of an error. A failure is logged once.
fn logged_causes() -> Vec<String> {
    lines_about("Permission denied")
        .into_iter()
        .filter(|(level, _)| *level == Level::ERROR)
        .map(|(_, message)| message)
        .collect()
}

/// Locks `TestLoopsRoute::test_500_does_not_say_what_went_wrong` and
/// `test_the_cause_is_in_the_log_with_its_traceback`. Python logs the traceback. Rust logs the
/// text of the cause.
#[tokio::test]
async fn a_loop_view_that_fails_does_not_say_what_went_wrong() {
    capture_logs();
    let clock = Failing::new();
    let (app, _config) = app_on(&clock, Config::default());
    fail_the_next_loop_view(&app, &clock).await;

    let failed = send(&app, "GET", "/api/loops", None).await;

    assert_eq!(failed.status, 500);
    assert_eq!(failed.json(), fixed_failure());
    failed.keeps_the_cause_away();
    let causes = logged_causes();
    assert!(
        causes.iter().any(|line| line.contains(SECRET)),
        "the cause is in the log: {causes:?}"
    );
}

/// Locks `TestLoopsRoute::test_it_answers_the_same_as_the_task_list_does`.
#[tokio::test]
async fn the_loop_view_answers_a_failure_as_the_task_list_does() {
    capture_logs();
    let listing_clock = Failing::new();
    let (listing_app, _config) = app_on(&listing_clock, Config::default());
    listing_clock.fail_monotonic_reads();
    let listing = send(&listing_app, "GET", "/api/tasks", None).await;

    let loops_clock = Failing::new();
    let (loops_app, _config) = app_on(&loops_clock, Config::default());
    fail_the_next_loop_view(&loops_app, &loops_clock).await;
    let loops = send(&loops_app, "GET", "/api/loops", None).await;

    assert_eq!((listing.status, listing.json()), (500, fixed_failure()));
    assert_eq!((loops.status, loops.json()), (500, fixed_failure()));
    listing.keeps_the_cause_away();
}

/// Locks `TestLoopsRoute::test_a_working_loop_view_is_unchanged`.
#[tokio::test]
async fn a_working_loop_view_is_unchanged() {
    let clock = Failing::new();
    let (app, _config) = app_on(&clock, Config::default());

    let reply = send(&app, "GET", "/api/loops", None).await;

    assert_eq!(reply.status, 200);
    let body = reply.json();
    assert_eq!(body["success"], true);
    assert_eq!(body["loops"], json!([]));
    assert!(body["server_time"].is_f64(), "{body}");
}

/// Locks `TestUpdateLanguageRoute::test_500_does_not_say_what_went_wrong` and
/// `test_the_cause_is_in_the_log_with_its_traceback`.
#[tokio::test]
async fn a_language_that_cannot_be_saved_does_not_say_what_went_wrong() {
    capture_logs();
    let clock = Failing::new();
    let (app, config) = app_on(&clock, Config::default());
    config.register_local_change_callback(Arc::new(|| panic!("{SECRET}")));

    let failed = send(
        &app,
        "POST",
        "/api/update-language",
        Some(json!({"language": "en"})),
    )
    .await;

    assert_eq!(failed.status, 500);
    let body = failed.json();
    assert_eq!(body["status"], "error");
    let updated_failed: Vec<String> = SUPPORTED_LANGS
        .iter()
        .map(|lang| get_locale_message("notify.updateFailed", lang, &[]))
        .collect();
    let message = body["message"].as_str().expect("a message").to_owned();
    assert!(updated_failed.contains(&message), "{message}");
    failed.keeps_the_cause_away();
    let causes = logged_causes();
    assert!(
        causes.iter().any(|line| line.contains(SECRET)),
        "the cause is in the log: {causes:?}"
    );
}

/// Locks `TestUpdateLanguageRoute::test_a_supported_language_is_saved` (four languages).
#[tokio::test]
async fn every_language_the_page_speaks_is_saved_in_the_web_ui_section() {
    for language in ["auto", "en", "zh-CN", "zh-TW"] {
        let clock = Failing::new();
        let (app, config) = app_on(&clock, Config::default());

        let reply = send(
            &app,
            "POST",
            "/api/update-language",
            Some(json!({"language": language})),
        )
        .await;

        assert_eq!(reply.status, 200, "{language}");
        assert_eq!(
            reply.json(),
            json!({"status": "success", "language": language})
        );
        assert_eq!(config.snapshot().web_ui.language, language);
    }
}

/// Locks `TestUpdateLanguageRoute::test_a_language_that_is_not_supported_is_still_a_400`.
#[tokio::test]
async fn a_language_that_is_not_supported_is_a_400_and_changes_nothing() {
    let clock = Failing::new();
    let (app, config) = app_on(&clock, Config::default());
    let before = config.snapshot().web_ui.language.clone();

    let reply = send(
        &app,
        "POST",
        "/api/update-language",
        Some(json!({"language": "tlh"})),
    )
    .await;

    assert_eq!(reply.status, 400);
    assert_eq!(
        reply.json(),
        json!({"status": "error", "message": "不支持的语言: tlh"})
    );
    assert_eq!(config.snapshot().web_ui.language, before);
}

/// Locks `test_a_refused_task_is_a_warning_not_an_error` of r935. The route refuses a task whose
/// id is taken with 409.
#[tokio::test]
async fn a_refused_task_is_a_warning_not_an_error() {
    capture_logs();
    let clock = Failing::new();
    let (app, _config) = app_on(&clock, Config::default());
    let body = json!({"task_id": "r935-dup", "prompt": "p"});
    assert_eq!(
        send(&app, "POST", "/api/tasks", Some(body.clone()))
            .await
            .status,
        200
    );

    let refused = send(&app, "POST", "/api/tasks", Some(body)).await;

    assert_eq!(refused.status, 409);
    let lines = lines_about("r935-dup");
    let errors: Vec<_> = lines
        .iter()
        .filter(|(level, _)| *level == Level::ERROR)
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
    let warnings: Vec<&str> = lines
        .iter()
        .filter(|(level, message)| *level == Level::WARN && message.contains("添加任务失败"))
        .map(|(_, message)| message.as_str())
        .collect();
    assert_eq!(
        warnings,
        ["添加任务失败（任务队列已满或任务ID重复）: r935-dup"]
    );
}
