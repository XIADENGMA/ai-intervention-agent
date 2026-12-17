//! The observability routes in process: who sees what, what a change of the log level does, and
//! what the state puts into health and metrics. The contract scenarios compare the same routes
//! with Python over HTTP. These tests say which rule broke.
//!
//! The log level and the ring of recent lines belong to the process, so every test takes the
//! same turn and puts the level back.

use std::net::SocketAddr;
use std::sync::Arc;

use ai_intervention_agent::clock::ManualClock;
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
use axum::http::{HeaderMap, Request};
use serde_json::{Value, json};
use tokio::sync::{Mutex, MutexGuard};
use tower::ServiceExt;

const TOKEN: &str = "0123456789abcdef-token";
const PORT: u16 = 8081;
const NOW: f64 = 1_700_000_000.0;
/// The `X-Forwarded-For` that makes a request from this computer look like a visitor from the
/// network. The scenarios use the same one.
const STRANGER: (&str, &str) = ("x-forwarded-for", "192.168.1.20");

static TURN: Mutex<()> = Mutex::const_new(());

async fn turn() -> MutexGuard<'static, ()> {
    let guard = TURN.lock().await;
    logging::clear_recent_logs();
    guard
}

struct Reply {
    status: u16,
    headers: HeaderMap,
    body: String,
}

impl Reply {
    fn header(&self, name: &str) -> &str {
        self.headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
    }

    fn json(&self) -> Value {
        serde_json::from_str(&self.body).expect("a JSON body")
    }
}

struct Rig {
    state: AppState,
    app: Router,
}

impl Rig {
    fn new() -> Self {
        Self::with(|_| {})
    }

    fn with(tweak: impl FnOnce(&mut Config)) -> Self {
        let mut config = Config::default();
        tweak(&mut config);
        Self::on(AppState::for_tests_on("127.0.0.1", PORT, config))
    }

    fn on(state: AppState) -> Self {
        Self {
            app: web::app(state.clone()),
            state,
        }
    }

    async fn send(
        &self,
        method: &str,
        target: &str,
        headers: &[(&str, &str)],
        body: &str,
    ) -> Reply {
        let mut builder = Request::builder()
            .method(method)
            .uri(target)
            .header("host", format!("127.0.0.1:{PORT}"));
        if !body.is_empty() {
            builder = builder.header("content-type", "application/json");
        }
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let mut request = builder.body(Body::from(body.to_owned())).expect("request");
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50_000))));
        let response = self.app.clone().oneshot(request).await.expect("served");
        let (parts, body) = response.into_parts();
        let bytes = to_bytes(body, 1 << 22).await.expect("body");
        Reply {
            status: parts.status.as_u16(),
            headers: parts.headers,
            body: String::from_utf8_lossy(&bytes).into_owned(),
        }
    }

    async fn get(&self, target: &str, headers: &[(&str, &str)]) -> Reply {
        self.send("GET", target, headers, "").await
    }

    async fn post_level(&self, headers: &[(&str, &str)], body: &str) -> Reply {
        self.send("POST", "/api/system/log-level", headers, body)
            .await
    }
}

/// Puts the root level back when a test ends, also when it fails.
struct LevelGuard(String);

impl LevelGuard {
    fn new() -> Self {
        Self(logging::current_level().root_level)
    }
}

impl Drop for LevelGuard {
    fn drop(&mut self) {
        let _ = logging::set_runtime_level(&self.0);
    }
}

fn bearer() -> (&'static str, String) {
    ("authorization", format!("Bearer {TOKEN}"))
}

const HOST_FIELDS: [&str; 3] = ["config_file_path", "web_ui_env_overrides", "build"];

#[tokio::test]
async fn health_shows_the_host_facts_to_this_computer_and_hides_them_from_the_rest() {
    let _turn = turn().await;
    let rig = Rig::new();
    let local = rig.get("/api/system/health", &[]).await.json();
    assert!(local["build"].is_object());
    assert!(local["web_ui_env_overrides"].is_object());
    let stranger = rig.get("/api/system/health", &[STRANGER]).await;
    assert_eq!(stranger.status, 200);
    let stranger = stranger.json();
    for field in HOST_FIELDS {
        assert!(stranger[field].is_null(), "{field} must be null");
    }
    // The part that monitoring reads is the same for both.
    assert_eq!(stranger["status"], local["status"]);
    assert_eq!(stranger["checks"], local["checks"]);
}

#[tokio::test]
async fn the_api_token_lets_a_visitor_from_the_network_see_the_host_facts() {
    let _turn = turn().await;
    let rig = Rig::with(|config| config.network_security.api_token = TOKEN.to_owned());
    let (name, value) = bearer();
    let with_bearer = rig
        .get("/api/system/health", &[STRANGER, (name, value.as_str())])
        .await
        .json();
    let with_header = rig
        .get("/api/system/health", &[STRANGER, ("x-api-token", TOKEN)])
        .await
        .json();
    let wrong = rig
        .get(
            "/api/system/health",
            &[STRANGER, ("x-api-token", "not-the-token-at-all")],
        )
        .await
        .json();
    for shown in [&with_bearer, &with_header] {
        assert!(shown["build"].is_object());
        assert!(shown["web_ui_env_overrides"].is_object());
    }
    assert!(wrong["build"].is_null());
}

#[tokio::test]
async fn the_health_route_reports_the_clock_and_the_state_it_was_given() {
    let _turn = turn().await;
    let rig = Rig::new();
    let report = rig.get("/api/system/health", &[]).await.json();
    assert_eq!(report["status"], "healthy");
    assert_eq!(report["ts_unix"], NOW as i64);
    assert_eq!(report["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(
        report["checks"]["task_queue"],
        json!({ "ok": true, "total": 0, "max_tasks": DEFAULT_MAX_TASKS })
    );
    assert_eq!(report["checks"]["sse_bus"]["subscriber_count"], 0);
    assert_eq!(report["checks"]["recent_errors"]["count_last_5min"], 0);
    assert_eq!(report["checks"]["notification"]["ok"], true);
}

#[tokio::test]
async fn an_error_line_in_the_ring_makes_health_degraded_and_metrics_count_it() {
    let _turn = turn().await;
    let rig = Rig::new();
    logging::global().record_to_ring(logging::ERROR, "tests", "something broke");
    let report = rig.get("/api/system/health", &[]).await;
    assert_eq!(report.status, 200);
    let report = report.json();
    assert_eq!(report["status"], "degraded");
    assert_eq!(report["checks"]["recent_errors"]["count_last_5min"], 1);
    assert_eq!(report["checks"]["recent_errors"]["buffer_total"], 1);
    let metrics = rig.get("/api/system/metrics", &[]).await;
    assert!(
        metrics.body.contains("\naiia_recent_errors_5min 1\n"),
        "{}",
        metrics.body
    );
}

#[tokio::test]
async fn metrics_are_plain_text_in_the_prometheus_format() {
    let _turn = turn().await;
    let rig = Rig::new();
    rig.state.events.emit("probe", &json!({}));
    let reply = rig.get("/api/system/metrics", &[]).await;
    assert_eq!(reply.status, 200);
    assert_eq!(
        reply.header("content-type"),
        "text/plain; version=0.0.4; charset=utf-8"
    );
    assert!(
        reply.body.starts_with("# HELP aiia_uptime_seconds "),
        "{}",
        reply.body
    );
    assert!(reply.body.ends_with('\n'));
    assert!(reply.body.contains("\naiia_sse_emit_total 1\n"));
    assert!(reply.body.contains("\naiia_task_queue_max 10\n"));
    assert!(
        reply
            .body
            .contains("aiia_sse_emit_by_type_total{event_type=\"probe\"} 1\n"),
        "{}",
        reply.body
    );
}

#[tokio::test]
async fn a_visitor_from_the_network_reads_the_level_and_may_not_change_it() {
    let _turn = turn().await;
    let rig = Rig::new();
    let read = rig.get("/api/system/log-level", &[STRANGER]).await;
    assert_eq!(read.status, 200);
    let read = read.json();
    assert_eq!(read["success"], true);
    assert_eq!(
        read["valid_levels"],
        json!(["DEBUG", "INFO", "WARNING", "ERROR", "CRITICAL"])
    );
    let refused = rig.post_level(&[STRANGER], r#"{"level":"debug"}"#).await;
    assert_eq!(refused.status, 403);
    assert_eq!(
        refused.json(),
        json!({
            "success": false,
            "error": "log-level changes require loopback caller or valid API token \
                      (Authorization: Bearer / X-API-Token)",
        })
    );
    assert_eq!(logging::current_level().root_level, read["root_level"]);
}

#[tokio::test]
async fn a_refused_visitor_is_refused_before_the_body_is_read() {
    let _turn = turn().await;
    let rig = Rig::new();
    // Only a route that reads the body can answer 413, so the status shows who read it.
    let oversize = ("content-length", "200000000");
    let body = r#"{"level":"debug"}"#;
    let refused = rig.post_level(&[STRANGER, oversize], body).await;
    assert_eq!(refused.status, 403);
    let allowed = rig.post_level(&[oversize], body).await;
    assert_eq!(allowed.status, 413);
}

#[tokio::test]
async fn the_token_or_this_computer_may_change_the_level_and_the_change_is_announced() {
    let _turn = turn().await;
    let _restore = LevelGuard::new();
    let rig = Rig::with(|config| config.network_security.api_token = TOKEN.to_owned());
    let (name, value) = bearer();
    let by_token = rig
        .post_level(
            &[STRANGER, (name, value.as_str())],
            r#"{"level":" error "}"#,
        )
        .await;
    assert_eq!(by_token.status, 200);
    let by_token = by_token.json();
    assert_eq!(by_token["success"], true);
    assert_eq!(by_token["new_level"], "ERROR");
    assert_eq!(by_token["logger"], "root");
    assert_eq!(logging::current_level().root_level, "ERROR");

    let local = rig.post_level(&[], r#"{"level":"warning"}"#).await.json();
    assert_eq!(local["old_level"], "ERROR");
    assert_eq!(local["new_level"], "WARNING");

    let history = rig.state.events.history_snapshot();
    let announced: Vec<(String, Value)> = history
        .iter()
        .filter(|event| event.event_type == "log_level_changed")
        .map(|event| {
            (
                event.event_type.clone(),
                serde_json::from_str(&event.serialized).expect("event JSON"),
            )
        })
        .collect();
    assert_eq!(announced.len(), 2, "{announced:?}");
    assert_eq!(announced[0].1["changed_by"], "192.168.1.20");
    assert_eq!(announced[0].1["new_level"], "ERROR");
    assert_eq!(announced[1].1["changed_by"], "127.0.0.1");
    assert_eq!(announced[1].1["old_level"], "ERROR");
}

#[tokio::test]
async fn a_level_that_cannot_be_applied_is_a_400_and_announces_nothing() {
    let _turn = turn().await;
    let _restore = LevelGuard::new();
    let rig = Rig::new();
    let missing = "missing or non-string `level` field";
    let table = [
        ("", missing),
        ("{}", missing),
        ("[]", missing),
        ("5", missing),
        ("not json", missing),
        (r#"{"level": 5}"#, missing),
        (r#"{"level": null}"#, missing),
        (r#"{"level": ["debug"]}"#, missing),
    ];
    for (body, error) in table {
        let reply = rig.post_level(&[], body).await;
        assert_eq!(reply.status, 400, "{body}");
        assert_eq!(
            reply.json(),
            json!({ "success": false, "error": error }),
            "{body}"
        );
    }
    for body in [
        r#"{"level":"loud"}"#,
        r#"{"level":""}"#,
        r#"{"level":"warn"}"#,
    ] {
        let reply = rig.post_level(&[], body).await;
        assert_eq!(reply.status, 400, "{body}");
        let error = reply.json()["error"].as_str().expect("text").to_owned();
        assert!(
            error.starts_with("log level '") && error.contains("is not valid; valid=('DEBUG'"),
            "{error}"
        );
    }
    assert!(
        rig.state
            .events
            .history_snapshot()
            .iter()
            .all(|event| event.event_type != "log_level_changed")
    );
}

#[tokio::test]
async fn recent_logs_come_oldest_first_and_cut_at_the_limit() {
    let _turn = turn().await;
    let rig = Rig::new();
    for n in 0..5 {
        logging::global().record_to_ring(logging::WARNING, "tests", &format!("line {n}"));
    }
    let all = rig.get("/api/system/recent-logs", &[]).await;
    assert_eq!(all.status, 200);
    let all = all.json();
    assert_eq!(all["success"], true);
    assert_eq!(all["count"], 5);
    let messages = |reply: &Value| -> Vec<String> {
        reply["entries"]
            .as_array()
            .expect("entries")
            .iter()
            .map(|entry| entry["message"].as_str().expect("text").to_owned())
            .collect()
    };
    assert_eq!(
        messages(&all),
        ["line 0", "line 1", "line 2", "line 3", "line 4"]
    );
    let two = rig.get("/api/system/recent-logs?limit=2", &[]).await.json();
    assert_eq!(messages(&two), ["line 3", "line 4"]);
    // A limit that is not accepted gives the default of 50, not a cut at 200 or at one.
    for query in ["limit=0", "limit=-3", "limit=abc", "limit=201", "limit="] {
        let reply = rig
            .get(&format!("/api/system/recent-logs?{query}"), &[])
            .await
            .json();
        assert_eq!(reply["count"], 5, "{query}");
    }
    let entry = &all["entries"][0];
    assert_eq!(entry["level_name"], "WARNING");
    assert_eq!(entry["level_no"], 30);
    assert_eq!(entry["logger_name"], "tests");
    assert!(entry["ts_unix"].is_i64() || entry["ts_unix"].is_u64());
    assert_eq!(
        entry.as_object().expect("entry").keys().collect::<Vec<_>>(),
        [
            "level_name",
            "level_no",
            "logger_name",
            "message",
            "ts_unix"
        ],
    );
}

#[tokio::test]
async fn the_config_path_in_health_is_the_one_of_the_open_file() {
    let _turn = turn().await;
    let dir = tempfile::tempdir().expect("temp dir");
    let dir_name = dir
        .path()
        .file_name()
        .and_then(|name| name.to_str())
        .expect("a name")
        .to_owned();
    let dir_name = dir_name.as_str();
    let file = dir.path().join("config.toml");
    let file_text = file.to_string_lossy().into_owned();
    let config = ConfigHandle::open(&file_text);
    let clock = Arc::new(ManualClock::new(NOW));
    let state = AppState::with_parts(
        "127.0.0.1".to_owned(),
        PORT,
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
    );
    let rig = Rig::on(state);
    let local = rig.get("/api/system/health", &[]).await.json();
    let shown = local["config_file_path"].as_str().expect("a path");
    // The system may spell the temp dir another way (`/var` and `/private/var`).
    assert!(shown.ends_with("/config.toml"), "{shown}");
    assert!(shown.contains(dir_name), "{shown}");
    let stranger = rig.get("/api/system/health", &[STRANGER]).await.json();
    assert!(stranger["config_file_path"].is_null());
}

/// Each route has its own count. The route that is left over answers while the other one is
/// refused.
#[tokio::test]
async fn each_route_stops_at_its_own_limit() {
    let _turn = turn().await;
    let table = [
        ("GET", "/api/system/health", 120, "/api/system/metrics"),
        ("GET", "/api/system/metrics", 120, "/api/system/health"),
        (
            "GET",
            "/api/system/log-level",
            60,
            "/api/system/recent-logs",
        ),
        (
            "GET",
            "/api/system/recent-logs",
            30,
            "/api/system/log-level",
        ),
    ];
    for (method, path, limit, free) in table {
        let rig = Rig::new();
        for n in 1..=limit {
            let reply = rig.send(method, path, &[], "").await;
            assert_eq!(reply.status, 200, "{path} request {n}");
            assert_eq!(reply.header("x-ratelimit-limit"), limit.to_string());
        }
        let refused = rig.send(method, path, &[], "").await;
        assert_eq!(refused.status, 429, "{path}");
        assert_eq!(refused.json(), json!({ "error": "rate_limit_exceeded" }));
        assert!(!refused.header("retry-after").is_empty());
        assert_eq!(rig.get(free, &[]).await.status, 200, "{free} after {path}");
    }
}

/// The two views of Python have a limit each, so the 31st change is refused while the level
/// can still be read, and a request that read the level 60 times does not stop a change.
#[tokio::test]
async fn the_two_methods_of_the_level_route_count_apart() {
    let _turn = turn().await;
    let _restore = LevelGuard::new();
    let rig = Rig::new();
    for n in 1..=30 {
        let reply = rig.post_level(&[], "{}").await;
        assert_eq!(reply.status, 400, "change {n}");
        assert_eq!(reply.header("x-ratelimit-limit"), "30");
    }
    assert_eq!(rig.post_level(&[], "{}").await.status, 429);
    let read = rig.get("/api/system/log-level", &[]).await;
    assert_eq!(read.status, 200);
    assert_eq!(read.header("x-ratelimit-limit"), "60");

    let rig = Rig::new();
    for _ in 0..61 {
        rig.get("/api/system/log-level", &[]).await;
    }
    assert_eq!(rig.get("/api/system/log-level", &[]).await.status, 429);
    assert_eq!(rig.post_level(&[], "{}").await.status, 400);
}
