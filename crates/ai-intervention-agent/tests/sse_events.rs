//! `GET /api/events` and `GET /api/system/sse-stats` through the whole request pipeline.
//!
//! The vectors and the scenarios compare these routes with Python. These tests say which rule of
//! the routes broke: the head of the answer, the replay, the token wall, the limits and the link
//! to the task queue. The last two tests read a stream over a real socket, the second one with
//! the client of the mcp slice.

use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::mcp::web_client::{Target, WebClient};
use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::tasks::{DEFAULT_MAX_TASKS, NewTask, TaskQueue};
use ai_intervention_agent::web::hosts::FixedCards;
use ai_intervention_agent::web::state::WebSettings;
use ai_intervention_agent::web::{self, AppState};
use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::Request;
use axum::response::Response;
use futures_util::{Stream, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tower::ServiceExt;

const TOKEN: &str = "0123456789abcdef-token";
const PORT: u16 = 8081;
const CONNECTED: &str = ": connected\n\n";

type Chunks = Pin<Box<dyn Stream<Item = Bytes> + Send>>;

struct Rig {
    state: AppState,
    app: Router,
    config: Arc<ConfigHandle>,
}

impl Rig {
    /// A Web UI on this computer only: no token is needed.
    fn local() -> Self {
        Self::on("127.0.0.1", Config::default())
    }

    /// A Web UI that listens on every address, so remote clients need the token.
    fn wide() -> Self {
        let mut config = Config::default();
        config.network_security.api_token = TOKEN.to_owned();
        Self::on("0.0.0.0", config)
    }

    fn on(host: &str, config: Config) -> Self {
        let clock = Arc::new(ManualClock::new(1_700_000_000.0));
        let config = Arc::new(ConfigHandle::new(config));
        let state = AppState::with_parts(
            host.to_owned(),
            PORT,
            Arc::clone(&config),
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
        Self {
            app: web::app(state.clone()),
            state,
            config,
        }
    }

    async fn send(
        &self,
        method: &str,
        target: &str,
        peer: &str,
        headers: &[(&str, &str)],
    ) -> Response {
        let mut builder = Request::builder()
            .method(method)
            .uri(target)
            .header("host", format!("127.0.0.1:{PORT}"));
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let mut request = builder.body(Body::empty()).expect("request");
        request.extensions_mut().insert(ConnectInfo(SocketAddr::new(
            peer.parse().expect("peer address"),
            50_000,
        )));
        self.app.clone().oneshot(request).await.expect("served")
    }

    async fn get(&self, target: &str) -> Response {
        self.send("GET", target, "127.0.0.1", &[]).await
    }

    /// Open the stream and take the comment frame that comes first.
    async fn open(&self, target: &str, headers: &[(&str, &str)]) -> Chunks {
        let response = self.send("GET", target, "127.0.0.1", headers).await;
        assert_eq!(response.status(), 200);
        chunks_of(response, true).await
    }
}

/// The chunks of a response body. With `skip_comment` the comment that opens the stream is
/// taken and checked.
async fn chunks_of(response: Response, skip_comment: bool) -> Chunks {
    let mut chunks: Chunks = Box::pin(
        response
            .into_body()
            .into_data_stream()
            .map(|item| item.expect("a chunk of the body")),
    );
    if skip_comment {
        assert_eq!(next(&mut chunks).await.as_deref(), Some(CONNECTED));
    }
    chunks
}

/// The next chunk as text, or `None` when the stream has ended. A stream that stays quiet for
/// 25 seconds sends a heartbeat, so a wait of 60 means that the stream hung.
async fn next(chunks: &mut Chunks) -> Option<String> {
    let item = tokio::time::timeout(Duration::from_secs(60), chunks.next())
        .await
        .expect("the stream hung");
    item.map(|bytes| String::from_utf8(bytes.to_vec()).expect("a frame is UTF-8"))
}

/// The ids and event names of the frames up to the first heartbeat.
async fn replayed(chunks: &mut Chunks) -> Vec<String> {
    let mut frames = Vec::new();
    while let Some(text) = next(chunks).await {
        if text.starts_with("event: heartbeat") {
            break;
        }
        let id = text.lines().find_map(|line| line.strip_prefix("id: "));
        let name = text.lines().find_map(|line| line.strip_prefix("event: "));
        frames.push(format!("{}:{}", id.unwrap_or("-"), name.unwrap_or("-")));
    }
    frames
}

fn emit_numbered(rig: &Rig, count: u64) {
    for number in 1..=count {
        rig.state
            .events
            .emit("task_changed", &json!({ "n": number }));
    }
}

fn header<'a>(response: &'a Response, name: &str) -> Option<&'a str> {
    response.headers().get(name)?.to_str().ok()
}

async fn json_of(response: Response) -> Value {
    let bytes = to_bytes(response.into_body(), 1 << 20).await.expect("body");
    serde_json::from_slice(&bytes).expect("a JSON body")
}

#[tokio::test(start_paused = true)]
async fn a_stream_has_the_head_of_an_event_stream_and_starts_with_a_comment() {
    let rig = Rig::local();
    let response = rig.get("/api/events").await;
    assert_eq!(response.status(), 200);
    assert_eq!(
        header(&response, "content-type"),
        Some("text/event-stream; charset=utf-8")
    );
    assert_eq!(header(&response, "cache-control"), Some("no-cache"));
    assert_eq!(header(&response, "x-accel-buffering"), Some("no"));
    assert_eq!(header(&response, "connection"), None);
    assert_eq!(header(&response, "content-length"), None);
    let mut chunks = chunks_of(response, false).await;
    assert_eq!(next(&mut chunks).await.as_deref(), Some(CONNECTED));
    assert_eq!(rig.state.events.subscriber_count(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_quiet_stream_sends_a_heartbeat_with_the_time_of_the_clock() {
    let rig = Rig::local();
    let mut chunks = rig.open("/api/events", &[]).await;
    assert_eq!(
        next(&mut chunks).await.as_deref(),
        Some("event: heartbeat\ndata: {\"ts_unix\":1700000000}\n\n")
    );
    assert_eq!(rig.state.events.stats_snapshot().heartbeat_total, 1);
}

#[tokio::test(start_paused = true)]
async fn a_head_request_gets_the_head_and_never_joins_the_bus() {
    let rig = Rig::local();
    for _ in 0..3 {
        let response = rig.send("HEAD", "/api/events", "127.0.0.1", &[]).await;
        assert_eq!(response.status(), 200);
        assert_eq!(
            header(&response, "content-type"),
            Some("text/event-stream; charset=utf-8")
        );
        assert_eq!(header(&response, "cache-control"), Some("no-cache"));
        assert_eq!(header(&response, "x-accel-buffering"), Some("no"));
        let body = to_bytes(response.into_body(), 1 << 20).await.expect("body");
        assert!(body.is_empty());
    }
    assert_eq!(rig.state.events.subscriber_count(), 0);

    // The head did not start the link to the task queue either. This task is lost to the bus.
    rig.state
        .tasks
        .add_task(NewTask::new("before", "asked before any stream"))
        .expect("a task");
    let _stream = rig.open("/api/events", &[]).await;
    rig.state.events.settle().await;
    assert_eq!(rig.state.events.latest_event_id(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_task_that_changes_reaches_the_open_stream_as_task_changed() {
    let rig = Rig::local();
    let mut chunks = rig.open("/api/events", &[]).await;
    rig.state
        .tasks
        .add_task(NewTask::new("t1", "a question"))
        .expect("a task");
    let frame = next(&mut chunks).await.expect("a frame");
    let (head, data) = frame.split_once("data: ").expect("a data line");
    assert_eq!(head, "id: 1\nevent: task_changed\n");
    let payload: Value = serde_json::from_str(data.trim_end()).expect("JSON data");
    assert_eq!(payload["task_id"], "t1");
    assert_eq!(payload["old_status"], Value::Null);
    assert_eq!(payload["new_status"], "active");
    assert_eq!(payload["stats"]["total"], 1);
    assert_eq!(payload["stats"]["max"], 10);
    let keys: Vec<&str> = payload
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(keys, ["task_id", "old_status", "new_status", "stats"]);
}

#[tokio::test(start_paused = true)]
async fn the_stats_route_counts_a_change_that_the_queue_announced_just_before() {
    let rig = Rig::local();
    let _stream = rig.open("/api/events", &[]).await;
    // Python emits inside the call that changes the task, so the next request finds the event on
    // the bus. The route has to wait for the link to the queue to catch up.
    rig.state
        .tasks
        .add_task(NewTask::new("t1", "a question"))
        .expect("a task");
    let stats = json_of(rig.get("/api/system/sse-stats").await).await;
    assert_eq!(stats["emit_total"], 1);
    assert_eq!(stats["latest_event_id"], 1);
    assert_eq!(stats["emit_by_type"]["task_changed"], 1);
}

#[tokio::test(start_paused = true)]
async fn the_query_and_the_header_ask_for_a_replay_and_the_query_wins() {
    let rig = Rig::local();
    emit_numbered(&rig, 5);
    let mut by_query = rig.open("/api/events?last_event_id=3", &[]).await;
    assert_eq!(
        replayed(&mut by_query).await,
        ["4:task_changed", "5:task_changed"]
    );
    let mut by_header = rig.open("/api/events", &[("last-event-id", "4")]).await;
    assert_eq!(replayed(&mut by_header).await, ["5:task_changed"]);
    let mut both = rig
        .open("/api/events?last_event_id=2", &[("last-event-id", "4")])
        .await;
    assert_eq!(
        replayed(&mut both).await,
        ["3:task_changed", "4:task_changed", "5:task_changed"]
    );
    // An empty query value falls back to the header.
    let mut empty = rig
        .open("/api/events?last_event_id=", &[("last-event-id", "4")])
        .await;
    assert_eq!(replayed(&mut empty).await, ["5:task_changed"]);
    // A query value that is not a number does not fall back to the header.
    let mut bad = rig
        .open("/api/events?last_event_id=abc", &[("last-event-id", "1")])
        .await;
    assert!(replayed(&mut bad).await.is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_id_that_is_no_positive_number_replays_nothing() {
    let rig = Rig::local();
    emit_numbered(&rig, 3);
    for text in [
        "abc",
        "-1",
        "0",
        "1.5",
        "0x2",
        "",
        "%20",
        "99999999999999999999",
    ] {
        let mut chunks = rig
            .open(&format!("/api/events?last_event_id={text}"), &[])
            .await;
        assert!(replayed(&mut chunks).await.is_empty(), "{text:?}");
    }
    let mut after_the_end = rig.open("/api/events?last_event_id=3", &[]).await;
    assert!(replayed(&mut after_the_end).await.is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_id_that_the_ring_forgot_gets_a_gap_warning_before_the_replay() {
    let rig = Rig::local();
    emit_numbered(&rig, 200);
    let mut chunks = rig.open("/api/events?last_event_id=1", &[]).await;
    assert_eq!(
        next(&mut chunks).await.as_deref(),
        Some("event: gap_warning\ndata: {\"reason\":\"history_evicted\",\"after_id\":1}\n\n")
    );
    let replay = replayed(&mut chunks).await;
    assert_eq!(replay.len(), 63);
    assert_eq!(replay.first().map(String::as_str), Some("73:task_changed"));
    assert_eq!(replay.last().map(String::as_str), Some("135:task_changed"));
    assert_eq!(rig.state.events.stats_snapshot().gap_warnings_emitted, 1);
}

#[tokio::test(start_paused = true)]
async fn the_stats_route_shows_the_bus() {
    let rig = Rig::local();
    let before = rig.get("/api/system/sse-stats").await;
    assert_eq!(before.status(), 200);
    assert_eq!(header(&before, "content-type"), Some("application/json"));
    let body = json_of(before).await;
    assert_eq!(body["success"], true);
    assert_eq!(body["emit_total"], 0);
    assert_eq!(body["subscriber_count"], 0);
    assert_eq!(body["latency_ms"]["count"], 0);
    assert_eq!(body["latency_ms"]["p50_ms"], Value::Null);
    assert_eq!(body["emit_by_type"], json!({}));

    let mut chunks = rig.open("/api/events", &[]).await;
    emit_numbered(&rig, 2);
    assert_eq!(replayed_until(&mut chunks, 2).await, 2);
    let body = json_of(rig.get("/api/system/sse-stats").await).await;
    assert_eq!(body["emit_total"], 2);
    assert_eq!(body["latest_event_id"], 2);
    assert_eq!(body["subscriber_count"], 1);
    assert_eq!(body["history_size"], 2);
    assert_eq!(body["emit_by_type"]["task_changed"], 2);
    assert_eq!(body["latency_ms"]["count"], 2);

    drop(chunks);
    let body = json_of(rig.get("/api/system/sse-stats").await).await;
    assert_eq!(body["subscriber_count"], 0);
}

/// Take `count` frames and return how many came.
async fn replayed_until(chunks: &mut Chunks, count: usize) -> usize {
    let mut seen = 0;
    while seen < count {
        if next(chunks).await.is_none() {
            break;
        }
        seen += 1;
    }
    seen
}

#[tokio::test(start_paused = true)]
async fn a_remote_client_needs_the_token_and_a_new_token_ends_its_stream() {
    let rig = Rig::wide();
    let refused = rig
        .send("GET", "/api/events", "10.0.0.9", &[])
        .await
        .status();
    assert_eq!(refused, 401);
    assert_eq!(rig.state.events.subscriber_count(), 0);

    let response = rig
        .send("GET", "/api/events", "10.0.0.9", &[("x-api-token", TOKEN)])
        .await;
    assert_eq!(response.status(), 200);
    let mut chunks = chunks_of(response, true).await;
    rig.state
        .events
        .emit("task_changed", &json!({ "task_id": "t1" }));
    assert!(
        next(&mut chunks)
            .await
            .is_some_and(|text| text.starts_with("id: 1\n"))
    );

    let mut rotated = Config::default();
    rotated.network_security.api_token = "a-different-token-0123".to_owned();
    rig.config.replace(rotated);
    rig.state
        .events
        .emit("task_changed", &json!({ "task_id": "t2" }));
    assert_eq!(next(&mut chunks).await, None);
    assert_eq!(rig.state.events.subscriber_count(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_client_on_this_computer_needs_no_token_even_on_a_wide_server() {
    let rig = Rig::wide();
    let response = rig.send("GET", "/api/events", "127.0.0.1", &[]).await;
    assert_eq!(response.status(), 200);
    let mut chunks = chunks_of(response, true).await;
    // Rotating the token does not end a stream that the wall never guarded.
    let mut rotated = Config::default();
    rotated.network_security.api_token = "a-different-token-0123".to_owned();
    rig.config.replace(rotated);
    rig.state
        .events
        .emit("task_changed", &json!({ "task_id": "t1" }));
    assert!(
        next(&mut chunks)
            .await
            .is_some_and(|text| text.starts_with("id: 1\n"))
    );
}

#[tokio::test(start_paused = true)]
async fn the_events_route_allows_300_a_minute_and_the_stats_route_60() {
    let rig = Rig::local();
    for call in 1..=300 {
        let status = rig
            .send("HEAD", "/api/events", "127.0.0.1", &[])
            .await
            .status();
        assert_eq!(status, 200, "call {call}");
    }
    let refused = rig.send("HEAD", "/api/events", "127.0.0.1", &[]).await;
    assert_eq!(refused.status(), 429);
    assert_eq!(header(&refused, "x-ratelimit-limit"), Some("300"));

    for call in 1..=60 {
        let status = rig.get("/api/system/sse-stats").await.status();
        assert_eq!(status, 200, "call {call}");
    }
    let refused = rig.get("/api/system/sse-stats").await;
    assert_eq!(refused.status(), 429);
    assert_eq!(header(&refused, "x-ratelimit-limit"), Some("60"));
}

#[tokio::test(start_paused = true)]
async fn other_methods_and_paths_get_the_json_errors_of_the_api() {
    let rig = Rig::local();
    for path in ["/api/events", "/api/system/sse-stats"] {
        for method in ["POST", "PUT", "DELETE", "PATCH"] {
            let response = rig.send(method, path, "127.0.0.1", &[]).await;
            assert_eq!(response.status(), 405, "{method} {path}");
            assert_eq!(header(&response, "allow"), Some("GET, HEAD, OPTIONS"));
            assert_eq!(
                json_of(response).await,
                json!({ "success": false, "error": "method_not_allowed" })
            );
        }
    }
    for path in ["/api/events/", "/api/events/1", "/api/system/sse-stats/"] {
        let response = rig.get(path).await;
        assert_eq!(response.status(), 404, "{path}");
        assert_eq!(
            json_of(response).await,
            json!({ "success": false, "error": "not_found" })
        );
    }
}

#[tokio::test]
async fn a_client_on_a_socket_gets_the_comment_at_once_and_each_event_as_it_is_emitted() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("address").port();
    let state = AppState::for_tests_on("127.0.0.1", port, Config::default());
    let server = tokio::spawn(web::serve(state.clone(), listener));

    let mut response = reqwest::Client::new()
        .get(format!("http://127.0.0.1:{port}/api/events"))
        .send()
        .await
        .expect("a response");
    assert_eq!(response.status(), 200);
    let content_type = response.headers().get("content-type");
    assert_eq!(
        content_type.and_then(|value| value.to_str().ok()),
        Some("text/event-stream; charset=utf-8")
    );
    assert!(response.headers().get("content-length").is_none());
    let wait = Duration::from_secs(10);
    let first = tokio::time::timeout(wait, response.chunk())
        .await
        .expect("the comment came in time")
        .expect("a chunk")
        .expect("a body");
    assert_eq!(&first[..], CONNECTED.as_bytes());

    state
        .events
        .emit("task_changed", &json!({ "task_id": "t1" }));
    let second = tokio::time::timeout(wait, response.chunk())
        .await
        .expect("the event came in time")
        .expect("a chunk")
        .expect("a body");
    assert_eq!(
        &second[..],
        b"id: 1\nevent: task_changed\ndata: {\"task_id\": \"t1\"}\n\n"
    );
    assert_eq!(state.events.subscriber_count(), 1);

    // The client goes away, and the bus drops its queue.
    drop(response);
    let mut waited = 0;
    while state.events.subscriber_count() > 0 {
        assert!(
            waited < 100,
            "the bus still holds the queue of a closed stream"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
        waited += 1;
    }
    state.shutdown_server();
    tokio::time::timeout(wait, server)
        .await
        .expect("the server stopped")
        .expect("the server task")
        .expect("a clean stop");
}

/// The line that the client of the mcp slice reads next, within 10 seconds.
async fn next_line(stream: &mut ai_intervention_agent::mcp::web_client::EventStream) -> String {
    tokio::time::timeout(Duration::from_secs(10), stream.next_line())
        .await
        .expect("a line came in time")
        .expect("a readable stream")
        .expect("the stream is still open")
}

#[tokio::test]
async fn the_client_of_the_mcp_slice_reads_the_lines_of_a_stream() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = listener.local_addr().expect("address");
    let state = AppState::for_tests_on("127.0.0.1", address.port(), Config::default());
    let server = tokio::spawn(web::serve(state.clone(), listener));

    let target = Target {
        host: "127.0.0.1".to_owned(),
        target_host: "127.0.0.1".to_owned(),
        port: i64::from(address.port()),
        base_url: format!("http://{address}"),
        token: None,
        timeout: Duration::from_secs(5),
        max_retries: 0,
    };
    let client = WebClient::new().expect("a client");
    let mut stream = client.events(&target).await.expect("an open stream");

    assert_eq!(next_line(&mut stream).await, ": connected");
    assert_eq!(next_line(&mut stream).await, "");

    state.events.emit(
        "config_changed",
        &json!({ "reason": "config_file_modified", "hint": "Refresh the page." }),
    );
    assert_eq!(next_line(&mut stream).await, "id: 1");
    assert_eq!(next_line(&mut stream).await, "event: config_changed");
    assert_eq!(
        next_line(&mut stream).await,
        "data: {\"reason\": \"config_file_modified\", \"hint\": \"Refresh the page.\"}"
    );
    assert_eq!(next_line(&mut stream).await, "");

    drop(stream);
    state.shutdown_server();
    tokio::time::timeout(Duration::from_secs(10), server)
        .await
        .expect("the server stopped")
        .expect("the server task")
        .expect("a clean stop");
}
