//! What the route tests of the gap-routes slice share. A recorder holds a body as base64 bytes or
//! as a nesting recipe, and a test sends it through the router the way a client on this computer
//! does.

// Every test target includes this module and uses a part of it, so each target sees the rest as
// unused. The items are all used by some target.
#![allow(dead_code)]

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, ThreadId};

use ai_intervention_agent::clock::{Clock, ManualClock};
use ai_intervention_agent::config::ConfigHandle;
use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::tasks::TaskQueue;
use ai_intervention_agent::web::hosts::FixedCards;
use ai_intervention_agent::web::state::WebSettings;
use ai_intervention_agent::web::{self, AppState};
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::Request;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use serde_json::Value;
use tower::ServiceExt;

/// The port that the apps of these tests listen on.
pub const PORT: u16 = 8081;

/// The app of the Web UI on the clock, the queue and the config that the caller made, so that a
/// test can reach the three parts after it has built the app.
pub fn app_with(clock: Arc<dyn Clock>, queue: Arc<TaskQueue>, config: Arc<ConfigHandle>) -> Router {
    let state = AppState::with_parts(
        "127.0.0.1".to_owned(),
        PORT,
        config,
        WebSettings::default(),
        clock.clone(),
        Arc::new(FixedCards::default()),
        queue,
        Arc::new(NotificationManager::new(
            SettingsHandle::default(),
            clock,
            None,
        )),
    );
    web::app(state)
}

/// A clock that fails when it is told to, as a route whose work goes wrong. The routes read the
/// clocks inside their blocking task, so a failure is the uncaught exception of the Python route.
///
/// Build it on the thread that runs the async test. `#[tokio::test]` runs the handlers and the
/// rate limiter on that thread, and the work of the queue on a blocking thread.
pub struct FailsOnCue {
    wall: ManualClock,
    monotonic_fails: AtomicBool,
    blocking_fails: AtomicBool,
    home: ThreadId,
}

impl FailsOnCue {
    pub fn new(unix_seconds: f64) -> Self {
        Self {
            wall: ManualClock::new(unix_seconds),
            monotonic_fails: AtomicBool::new(false),
            blocking_fails: AtomicBool::new(false),
            home: thread::current().id(),
        }
    }

    /// From now on a read of the monotonic clock panics, on any thread.
    pub fn arm(&self) {
        self.monotonic_fails.store(true, Ordering::SeqCst);
    }

    /// From now on a read of either clock panics on a blocking thread and works on the thread of
    /// the test. The rate limiter reads the wall clock before a handler runs, and a panic there
    /// gives the generic page, as a failing limiter does in Flask. Only the work of the queue
    /// should fail, and that work is the part that runs on a blocking thread.
    pub fn arm_blocking(&self) {
        self.blocking_fails.store(true, Ordering::SeqCst);
    }

    fn fails_here(&self) -> bool {
        self.blocking_fails.load(Ordering::SeqCst) && thread::current().id() != self.home
    }
}

impl Clock for FailsOnCue {
    fn unix_seconds(&self) -> f64 {
        assert!(
            !self.fails_here(),
            "the work fails: /Users/secret/path exploded, config store unavailable"
        );
        self.wall.unix_seconds()
    }

    fn monotonic_seconds(&self) -> f64 {
        assert!(
            !self.monotonic_fails.load(Ordering::SeqCst) && !self.fails_here(),
            "the work fails: /Users/secret/path exploded, config store unavailable"
        );
        self.wall.monotonic_seconds()
    }
}

pub struct Answer {
    pub status: u16,
    /// The media type of the answer, without its parameters.
    pub kind: String,
    /// The `Content-Type` header as it was sent, with its parameters. Empty when there is none.
    pub content_type: String,
    pub text: String,
}

/// The bytes of a body, as a recorder holds them: `b64`, or `repeat` as
/// `[open, count, close, count]` for a nesting that is too long to store.
pub fn body_of(case: &Value) -> Vec<u8> {
    if let Some(encoded) = case.get("b64").and_then(Value::as_str) {
        return B64.decode(encoded).expect("base64");
    }
    let recipe = case["repeat"]
        .as_array()
        .unwrap_or_else(|| panic!("a body needs b64 or repeat: {case}"));
    let count = |index: usize| usize::try_from(recipe[index].as_u64().expect("a count"));
    let text = |index: usize| recipe[index].as_str().expect("a piece of text");
    let opens = text(0).repeat(count(1).expect("a small count"));
    let closes = text(2).repeat(count(3).expect("a small count"));
    format!("{opens}{closes}").into_bytes()
}

/// A POST from this computer. `content_type` is `None` for a request with no such header.
pub async fn post(
    app: &Router,
    target: &str,
    content_type: Option<&str>,
    accept_language: Option<&str>,
    body: Vec<u8>,
) -> Answer {
    send(app, "POST", target, content_type, accept_language, body).await
}

/// A GET from this computer.
pub async fn get(app: &Router, target: &str) -> Answer {
    send(app, "GET", target, None, None, Vec::new()).await
}

/// A request from this computer.
pub async fn send(
    app: &Router,
    method: &str,
    target: &str,
    content_type: Option<&str>,
    accept_language: Option<&str>,
    body: Vec<u8>,
) -> Answer {
    let mut builder = Request::builder()
        .method(method)
        .uri(target)
        .header("host", format!("127.0.0.1:{PORT}"));
    if let Some(value) = content_type {
        builder = builder.header("content-type", value);
    }
    if let Some(value) = accept_language {
        builder = builder.header("accept-language", value);
    }
    let mut request = builder.body(Body::from(body)).expect("request");
    request.extensions_mut().insert(ConnectInfo(SocketAddr::new(
        "127.0.0.1".parse().expect("peer address"),
        50_000,
    )));
    let response = app.clone().oneshot(request).await.expect("served");
    let (parts, body) = response.into_parts();
    let bytes = to_bytes(body, 1 << 22).await.expect("body");
    let content_type = parts
        .headers
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let kind = content_type
        .split(';')
        .next()
        .map(|value| value.trim().to_ascii_lowercase())
        .unwrap_or_default();
    Answer {
        status: parts.status.as_u16(),
        kind,
        content_type,
        text: String::from_utf8_lossy(&bytes).into_owned(),
    }
}
