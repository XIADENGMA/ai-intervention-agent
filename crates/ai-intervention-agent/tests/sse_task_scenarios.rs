//! The scenarios `sse_task_changed`, `sse_replay` and `sse_lazy_registration` are pending, because
//! they create tasks with `POST /api/tasks`, which the tasks-write slice ports. These tests play
//! the same steps with the task queue in the place of that route and compare what the streams
//! carry with the golden files of the Python oracle. The events, the replays and the stats show
//! that only the route is missing. Once the route exists, the scenarios cover this and the tests
//! can go.

use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::tasks::{DEFAULT_MAX_TASKS, NewTask, TaskQueue};
use ai_intervention_agent::web::hosts::FixedCards;
use ai_intervention_agent::web::state::WebSettings;
use ai_intervention_agent::web::{self, AppState};
use aiia_contract::Layout;
use aiia_contract::transcript::{Body, Transcript};
use aiia_contract::vectors::Replay;
use axum::Router;
use axum::body::{Body as HttpBody, Bytes, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::Request;
use axum::response::Response;
use futures_util::{Stream, StreamExt};
use serde_json::{Value, json};
use tower::ServiceExt;

const PORT: u16 = 8081;

type Chunks = Pin<Box<dyn Stream<Item = Bytes> + Send>>;

struct Rig {
    state: AppState,
    app: Router,
}

impl Rig {
    fn new() -> Self {
        let clock = Arc::new(ManualClock::new(1_700_000_000.0));
        let state = AppState::with_parts(
            "127.0.0.1".to_owned(),
            PORT,
            Arc::new(ConfigHandle::new(Config::default())),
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
        }
    }

    async fn send(&self, method: &str, target: &str, headers: &[(&str, &str)]) -> Response {
        let mut builder = Request::builder()
            .method(method)
            .uri(target)
            .header("host", format!("127.0.0.1:{PORT}"));
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let mut request = builder.body(HttpBody::empty()).expect("request");
        request.extensions_mut().insert(ConnectInfo(SocketAddr::new(
            "127.0.0.1".parse().expect("peer address"),
            50_000,
        )));
        self.app.clone().oneshot(request).await.expect("served")
    }

    /// Open a stream and take the comment that comes first.
    async fn open(&self, target: &str, headers: &[(&str, &str)]) -> Chunks {
        let response = self.send("GET", target, headers).await;
        assert_eq!(response.status(), 200);
        let mut chunks: Chunks = Box::pin(
            response
                .into_body()
                .into_data_stream()
                .map(|item| item.expect("a chunk of the body")),
        );
        let first = chunks.next().await.expect("the comment");
        assert_eq!(&first[..], b": connected\n\n");
        chunks
    }

    /// What `POST /api/tasks` does to the queue.
    fn create_task(&self, task_id: &str, prompt: &str) {
        self.state
            .tasks
            .add_task(NewTask::new(task_id, prompt))
            .expect("a task");
    }

    async fn stats(&self) -> Value {
        let response = self.send("GET", "/api/system/sse-stats", &[]).await;
        assert_eq!(response.status(), 200);
        let bytes = to_bytes(response.into_body(), 1 << 20).await.expect("body");
        serde_json::from_slice(&bytes).expect("JSON stats")
    }
}

fn golden(name: &str) -> Transcript {
    Layout::discover()
        .expect("the workspace")
        .load_golden(name)
        .expect("the golden file of the oracle")
}

fn step_body<'a>(golden: &'a Transcript, step: &str) -> &'a Body {
    &golden
        .exchanges
        .iter()
        .find(|exchange| exchange.step == step)
        .unwrap_or_else(|| panic!("the golden has no step {step}"))
        .response
        .body
}

/// The `{event, data}` pairs and the `timed_out` flag that the oracle recorded for a collect step.
fn recorded_events(golden: &Transcript, step: &str) -> (Vec<Value>, bool) {
    match step_body(golden, step) {
        Body::Sse { events, timed_out } => (
            events
                .iter()
                .map(|event| json!({ "event": event.event, "data": event.data }))
                .collect(),
            *timed_out,
        ),
        other => panic!("step {step} is not a stream: {other:?}"),
    }
}

/// `sse_collect`: take up to `count` events, and stop when `wait` has passed.
async fn collect(chunks: &mut Chunks, count: usize, wait: Duration) -> (Vec<Value>, bool) {
    let deadline = tokio::time::Instant::now() + wait;
    let mut events = Vec::new();
    while events.len() < count {
        let Ok(next) = tokio::time::timeout_at(deadline, chunks.next()).await else {
            return (events, true);
        };
        let Some(bytes) = next else {
            break;
        };
        let text = String::from_utf8(bytes.to_vec()).expect("a frame is UTF-8");
        let line = |prefix: &str| text.lines().find_map(|line| line.strip_prefix(prefix));
        let data: Value = serde_json::from_str(line("data: ").expect("a data line")).expect("JSON");
        events.push(json!({ "event": line("event: "), "data": data }));
    }
    (events, false)
}

async fn check_collect(
    replay: &mut Replay,
    golden: &Transcript,
    step: &str,
    chunks: &mut Chunks,
    (count, wait): (usize, Duration),
) {
    let (want, want_timed_out) = recorded_events(golden, step);
    let (got, timed_out) = collect(chunks, count, wait).await;
    replay.check(
        step,
        &json!({ "count": count }),
        &json!({ "events": got, "timed_out": timed_out }),
        &json!({ "events": want, "timed_out": want_timed_out }),
    );
}

/// The stats of the route against the recorded body. The two quantiles are numbers that move,
/// so only their presence counts.
fn check_stats(replay: &mut Replay, golden: &Transcript, step: &str, got: &Value) {
    let Body::Json { value: want } = step_body(golden, step) else {
        panic!("step {step} is not JSON");
    };
    let shape = |stats: &Value| {
        let mut stats = stats.clone();
        for quantile in ["p50_ms", "p95_ms"] {
            let present = stats["latency_ms"][quantile].is_number();
            stats["latency_ms"][quantile] = json!(present);
        }
        stats
    };
    replay.check(step, &json!({}), &shape(got), &shape(want));
}

const NOT_AT_ALL: Duration = Duration::from_millis(700);
const AT_ONCE: Duration = Duration::from_secs(5);

#[tokio::test(start_paused = true)]
async fn task_changed_events_match_the_oracle() {
    let golden = golden("sse_task_changed");
    let rig = Rig::new();
    let mut replay = Replay::new();

    let mut open = rig.open("/api/events", &[]).await;
    rig.create_task("sse-t1", "first question");
    check_collect(&mut replay, &golden, "event_first", &mut open, (1, AT_ONCE)).await;
    rig.create_task("sse-t2", "second question");
    check_collect(
        &mut replay,
        &golden,
        "event_second",
        &mut open,
        (1, AT_ONCE),
    )
    .await;
    check_stats(&mut replay, &golden, "stats", &rig.stats().await);
    replay.finish("sse_task_changed");
}

#[tokio::test(start_paused = true)]
async fn replays_match_the_oracle() {
    let golden = golden("sse_replay");
    let rig = Rig::new();
    let mut replay = Replay::new();

    let mut live = rig.open("/api/events", &[]).await;
    rig.create_task("sse-r1", "one");
    rig.create_task("sse-r2", "two");
    rig.create_task("sse-r3", "three");
    check_collect(&mut replay, &golden, "live_events", &mut live, (3, AT_ONCE)).await;

    let mut from_header = rig.open("/api/events", &[("last-event-id", "1")]).await;
    check_collect(
        &mut replay,
        &golden,
        "header_events",
        &mut from_header,
        (2, AT_ONCE),
    )
    .await;

    let mut from_query = rig.open("/api/events?last_event_id=2", &[]).await;
    check_collect(
        &mut replay,
        &golden,
        "query_events",
        &mut from_query,
        (1, AT_ONCE),
    )
    .await;

    let mut query_wins = rig
        .open("/api/events?last_event_id=2", &[("last-event-id", "0")])
        .await;
    check_collect(
        &mut replay,
        &golden,
        "query_wins_events",
        &mut query_wins,
        (1, AT_ONCE),
    )
    .await;

    let mut at_the_end = rig.open("/api/events?last_event_id=3", &[]).await;
    check_collect(
        &mut replay,
        &golden,
        "at_the_end_events",
        &mut at_the_end,
        (1, NOT_AT_ALL),
    )
    .await;

    let mut bad_query = rig
        .open("/api/events?last_event_id=abc", &[("last-event-id", "1")])
        .await;
    check_collect(
        &mut replay,
        &golden,
        "bad_query_events",
        &mut bad_query,
        (1, NOT_AT_ALL),
    )
    .await;

    check_stats(&mut replay, &golden, "stats", &rig.stats().await);
    replay.finish("sse_replay");
}

#[tokio::test(start_paused = true)]
async fn the_bus_listens_only_after_the_first_stream_like_the_oracle() {
    let golden = golden("sse_lazy_registration");
    let rig = Rig::new();
    let mut replay = Replay::new();

    let head = rig.send("HEAD", "/api/events", &[]).await;
    assert_eq!(head.status(), 200);
    rig.create_task("sse-early", "created before any stream");
    check_stats(&mut replay, &golden, "stats_early", &rig.stats().await);

    let mut open = rig.open("/api/events", &[]).await;
    rig.create_task("sse-late", "created after the first stream");
    check_collect(&mut replay, &golden, "event_late", &mut open, (1, AT_ONCE)).await;
    check_stats(&mut replay, &golden, "stats_late", &rig.stats().await);
    replay.finish("sse_lazy_registration");
}
