//! The log level route when the event bus fails.
//!
//! The level changes first and is announced after. When the bus fails, the level stays changed,
//! the answer is still a 200, and the failure is one line at debug level. The bus fails here for
//! real: it reads the monotonic clock to time the event, and that read panics. No other part of
//! the request reads that clock.
//!
//! Locks `TestFailOpenBehavior` of `tests/test_log_level_sse_event_r192.py`. The cases that name
//! the event itself are played by the scenario `system_obs_log_level_event`.

mod tasks_gap_support;

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ai_intervention_agent::clock::{Clock, ManualClock};
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::logging;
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

const CAUSE: &str = "SSE blown up";
const EMIT_FAILED: &str = "log_level_changed SSE emit failed";

/// A clock whose monotonic reads fail once it is armed.
struct BreaksTheBus {
    inner: ManualClock,
    armed: AtomicBool,
}

impl Clock for BreaksTheBus {
    fn unix_seconds(&self) -> f64 {
        self.inner.unix_seconds()
    }

    fn monotonic_seconds(&self) -> f64 {
        assert!(!self.armed.load(Ordering::SeqCst), "{CAUSE}");
        self.inner.monotonic_seconds()
    }
}

/// Puts the root level back when the test ends, also when it fails.
struct LevelGuard(String);

impl Drop for LevelGuard {
    fn drop(&mut self) {
        let _ = logging::set_runtime_level(&self.0);
    }
}

fn app_on(clock: &Arc<BreaksTheBus>) -> Router {
    let clock: Arc<dyn Clock> = clock.clone();
    let state = AppState::with_parts(
        "127.0.0.1".to_owned(),
        8081,
        Arc::new(ConfigHandle::new(Config::default())),
        WebSettings::default(),
        Arc::clone(&clock),
        Arc::new(FixedCards::default()),
        Arc::new(TaskQueue::new(DEFAULT_MAX_TASKS, None, Arc::clone(&clock))),
        Arc::new(NotificationManager::new(
            SettingsHandle::default(),
            clock,
            None,
        )),
    );
    web::app(state)
}

async fn post_level(app: &Router, level: &str) -> (u16, String) {
    let body = json!({ "level": level }).to_string();
    let mut request = Request::builder()
        .method("POST")
        .uri("/api/system/log-level")
        .header("host", "127.0.0.1:8081")
        .header("content-type", "application/json")
        .header("content-length", body.len().to_string())
        .body(Body::from(body))
        .expect("request");
    request
        .extensions_mut()
        .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50_000))));
    let response = app.clone().oneshot(request).await.expect("served");
    let status = response.status().as_u16();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.expect("body");
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

/// `test_post_returns_200_when_emit_raises`, `test_log_level_actually_changed_despite_emit_failure`
/// and `test_emit_exception_logged_at_debug`. A change that the bus cannot announce is a change
/// and a 200 with the usual body. The failure is one line at debug level, and the client never
/// reads its cause.
#[tokio::test]
async fn a_bus_that_fails_does_not_undo_the_level_or_turn_the_answer_into_an_error() {
    capture_logs();
    // The level goes to DEBUG, and the switch writes a line to the stderr of the process.
    logging::global().set_sink(Box::new(std::io::sink()));
    let before = logging::current_level().root_level;
    let _restore = LevelGuard(before.clone());
    let clock = Arc::new(BreaksTheBus {
        inner: ManualClock::new(1_700_000_000.0),
        armed: AtomicBool::new(false),
    });
    let app = app_on(&clock);
    clock.armed.store(true, Ordering::SeqCst);

    let (status, body) = post_level(&app, "DEBUG").await;

    assert_eq!(status, 200, "{body}");
    let body: Value = serde_json::from_str(&body).expect("a JSON body");
    assert_eq!(
        body,
        json!({"success": true, "old_level": before, "new_level": "DEBUG", "logger": "root"})
    );
    assert_eq!(logging::current_level().root_level, "DEBUG");
    assert_ne!(before, "DEBUG", "the test needs a level that changes");
    let failures = lines_about(EMIT_FAILED);
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert_eq!(failures[0].0, Level::DEBUG);
    assert!(failures[0].1.contains(CAUSE), "{failures:?}");
}
