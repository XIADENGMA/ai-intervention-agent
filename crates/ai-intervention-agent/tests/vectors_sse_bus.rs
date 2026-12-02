//! Replays `contract/vectors/sse_bus.json`, recorded from the real Python stream.
//!
//! A script is a list of ops: events that are emitted, ticks of the clock, streams that are opened
//! and read, and the stats of the bus. The recorder ran each script against `GET /api/events` of
//! the Flask app, on a clock it could move, with a queue that answers at once when it is empty.
//! That stands for the 25 seconds before a heartbeat. Here the same ops go through `web::app`, and
//! the paused clock of tokio lets the 25 seconds pass without waiting.
//!
//! The scripts that read `schema_validate_mode` build the bus by hand. The mode comes from the
//! environment when the bus is made, and a test may not change the environment.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::tasks::{DEFAULT_MAX_TASKS, TaskQueue};
use ai_intervention_agent::web::hosts::FixedCards;
use ai_intervention_agent::web::sse::mode::ENV_VAR;
use ai_intervention_agent::web::sse::stream::frames;
use ai_intervention_agent::web::sse::{EventBus, SchemaMode};
use ai_intervention_agent::web::state::WebSettings;
use ai_intervention_agent::web::{self, AppState};
use aiia_contract::vectors::{self, Replay};
use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, HeaderValue, Request};
use axum::response::Response;
use futures_util::{Stream, StreamExt};
use serde_json::{Map, Value, json};
use tower::ServiceExt;

const TOKEN: &str = "0123456789abcdef-token";
const ROTATED_TOKEN: &str = "a-different-token-0123";
const PORT: u16 = 8081;
const START_UNIX: f64 = 1_700_000_000.0;
const LOOPBACK: &str = "127.0.0.1";
const REMOTE: &str = "10.0.0.9";

/// A stream that waits longer than this has hung. The heartbeat comes after 25 seconds.
const HUNG_AFTER: Duration = Duration::from_secs(60);

type Chunks = Pin<Box<dyn Stream<Item = Bytes> + Send>>;

fn config_with(token: &str) -> Config {
    let mut config = Config::default();
    config.network_security.api_token = token.to_owned();
    config
}

/// A chunk of more than 600 characters is shown as its length, its start and its end, as the
/// recorder shows it.
fn show(text: &str) -> Value {
    let count = text.chars().count();
    if count <= 600 {
        return json!(text);
    }
    let head: String = text.chars().take(120).collect();
    let tail: String = text.chars().skip(count - 40).collect();
    json!({ "len": count, "head": head, "tail": tail })
}

/// `{"$blob": n}` and `{"$wide": n}` stand for payloads that are too big to keep in the file.
fn expand(data: &Value) -> Value {
    if let Some(map) = data.as_object()
        && map.len() == 1
    {
        let repeat = |key: &str, unit: &str| {
            map.get(key)
                .and_then(Value::as_u64)
                .map(|count| unit.repeat(usize::try_from(count).expect("a count")))
        };
        if let Some(text) = repeat("$blob", "x") {
            return json!({ "b": text });
        }
        if let Some(text) = repeat("$wide", "\u{4e2d}") {
            return json!({ "t": text });
        }
    }
    data.clone()
}

/// The bytes that a client sends for a header value that Python holds as text: one byte for each
/// character, as the WSGI environ does it.
fn latin1(text: &str) -> Vec<u8> {
    text.chars()
        .map(|c| u8::try_from(u32::from(c)).expect("a latin-1 character"))
        .collect()
}

fn header_text(headers: &HeaderMap, name: &str) -> Value {
    headers.get(name).map_or(Value::Null, |value| {
        json!(String::from_utf8_lossy(value.as_bytes()))
    })
}

fn head_of(headers: &HeaderMap, show_length: bool) -> Value {
    let mut head = Map::new();
    for name in ["content-type", "cache-control", "x-accel-buffering"] {
        head.insert(name.to_owned(), header_text(headers, name));
    }
    if show_length {
        head.insert(
            "has_length".to_owned(),
            json!(headers.contains_key("content-length")),
        );
    }
    head.insert(
        "has_connection".to_owned(),
        json!(headers.contains_key("connection")),
    );
    Value::Object(head)
}

/// Take chunks the way the recorder does: `count` of them, or all up to the first heartbeat, and
/// stop when the stream ends.
async fn take(
    stream: &mut Chunks,
    count: Option<usize>,
    until_heartbeat: bool,
) -> (Vec<Value>, bool) {
    let mut chunks = Vec::new();
    while count.is_none_or(|limit| chunks.len() < limit) {
        let next = tokio::time::timeout(HUNG_AFTER, stream.next())
            .await
            .expect("the stream hung");
        let Some(bytes) = next else {
            return (chunks, true);
        };
        let text = String::from_utf8(bytes.to_vec()).expect("a frame is UTF-8");
        let heartbeat = text.starts_with("event: heartbeat");
        chunks.push(show(&text));
        if until_heartbeat && heartbeat {
            break;
        }
    }
    (chunks, false)
}

struct World {
    clock: Arc<ManualClock>,
    config: Arc<ConfigHandle>,
    bus: EventBus,
    /// The scripts that only look at the bus have none.
    app: Option<Router>,
    streams: HashMap<String, Chunks>,
}

impl World {
    /// `env` is the value of `AIIA_SSE_SCHEMA_VALIDATE` for the bus, when the script sets one.
    fn new(env: Option<&str>) -> Self {
        let clock = Arc::new(ManualClock::new(START_UNIX));
        let config = Arc::new(ConfigHandle::new(config_with(TOKEN)));
        if let Some(text) = env {
            return Self {
                bus: EventBus::with_mode(clock.clone(), SchemaMode::parse(text)),
                app: None,
                streams: HashMap::new(),
                clock,
                config,
            };
        }
        let state = AppState::with_parts(
            "0.0.0.0".to_owned(),
            PORT,
            Arc::clone(&config),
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
            bus: state.events.clone(),
            app: Some(web::app(state)),
            streams: HashMap::new(),
            clock,
            config,
        }
    }

    async fn send(
        &self,
        method: &str,
        target: &str,
        peer: &str,
        headers: &[(&str, Vec<u8>)],
    ) -> Response {
        let mut builder = Request::builder()
            .method(method)
            .uri(target)
            .header("host", format!("127.0.0.1:{PORT}"));
        for (name, value) in headers {
            builder = builder.header(
                *name,
                HeaderValue::from_bytes(value).expect("a header value"),
            );
        }
        let mut request = builder.body(Body::empty()).expect("request");
        request.extensions_mut().insert(ConnectInfo(SocketAddr::new(
            peer.parse().expect("peer address"),
            50_000,
        )));
        self.app
            .clone()
            .expect("this script has an app")
            .oneshot(request)
            .await
            .expect("served")
    }

    /// Run an op. The answer is what the op shows, and `None` for an op that changes the world.
    async fn run(&mut self, op: &Value) -> Option<Value> {
        let name = op["op"].as_str().expect("an op name");
        match name {
            "emit" => {
                let event_type = op["type"].as_str().expect("a type");
                self.bus.emit(event_type, &expand(&op["data"]));
                None
            }
            "emit_n" => {
                self.emit_numbered(op, op["count"].as_u64().expect("a count"));
                None
            }
            "tick" => {
                let nanoseconds = op["ns"].as_i64().expect("nanoseconds");
                self.clock.advance(nanoseconds as f64 / 1e9);
                None
            }
            "latency" => {
                for value in op["values"].as_array().expect("values") {
                    self.bus
                        .record_latency_ns(value.as_i64().expect("a latency"));
                }
                None
            }
            "bump" => {
                self.bus.bump_heartbeat();
                None
            }
            "guard" => {
                let token = if op["open"].as_bool().expect("open") {
                    TOKEN
                } else {
                    ROTATED_TOKEN
                };
                self.config.replace(config_with(token));
                None
            }
            "close" => {
                self.streams.remove(op["name"].as_str().expect("a name"));
                None
            }
            "open" => Some(self.open(op).await),
            "read" => Some(self.read(op, false).await),
            "drain" => Some(self.read(op, true).await),
            "pump" => Some(self.pump(op).await),
            "head" => Some(self.head().await),
            "stats" => Some(json!({ "op": "stats", "stats": self.bus.stats_snapshot().to_json() })),
            "stats_route" => Some(self.stats_route().await),
            "history" => Some(self.history(op)),
            other => panic!("the recorder wrote an op that the replay does not know: {other}"),
        }
    }

    fn emit_numbered(&self, op: &Value, count: u64) {
        let event_type = op["type"].as_str().unwrap_or("task_changed");
        for number in 1..=count {
            self.bus.emit(event_type, &json!({ "n": number }));
        }
    }

    async fn open(&mut self, op: &Value) -> Value {
        let name = op["name"].as_str().expect("a name").to_owned();
        let mut shown = Map::new();
        shown.insert("op".to_owned(), json!("open"));
        shown.insert("name".to_owned(), json!(name));
        // A Python generator that has ended answers `StopIteration` to each later `next()`. A
        // stream of Rust may not be polled after its end, so the replay fuses it.
        let mut stream: Chunks = if op["bare"].as_bool().unwrap_or(false) {
            let subscription = self.bus.subscribe(None);
            Box::pin(
                frames(self.bus.clone(), subscription, None)
                    .map(|item| item.expect("a frame cannot fail"))
                    .fuse(),
            )
        } else {
            let response = self.get_events(op).await;
            shown.insert("status".to_owned(), json!(response.status().as_u16()));
            shown.insert("head".to_owned(), head_of(response.headers(), true));
            Box::pin(
                response
                    .into_body()
                    .into_data_stream()
                    .map(|item| item.expect("a chunk of the body"))
                    .fuse(),
            )
        };
        // A WSGI server pulls the first chunk at once to send the head, and so does the recorder.
        let (first, _) = take(&mut stream, Some(1), false).await;
        shown.insert("first".to_owned(), json!(first));
        self.streams.insert(name, stream);
        Value::Object(shown)
    }

    async fn get_events(&self, op: &Value) -> Response {
        let mut target = "/api/events".to_owned();
        if let Some(query) = op["query"].as_str() {
            target.push('?');
            target.push_str(query);
        }
        let mut headers = Vec::new();
        if let Some(text) = op["header"].as_str() {
            headers.push(("last-event-id", latin1(text)));
        }
        let guarded = op["guard"].as_bool().unwrap_or(false);
        if guarded {
            headers.push(("x-api-token", TOKEN.as_bytes().to_vec()));
        }
        let peer = if guarded { REMOTE } else { LOOPBACK };
        self.send("GET", &target, peer, &headers).await
    }

    async fn read(&mut self, op: &Value, until_heartbeat: bool) -> Value {
        let name = op["name"].as_str().expect("a name");
        let count = op["count"]
            .as_u64()
            .map(|count| usize::try_from(count).expect("a count"));
        let stream = self.streams.get_mut(name).expect("an open stream");
        let (chunks, ended) = take(stream, count, until_heartbeat).await;
        json!({
            "op": if until_heartbeat { "drain" } else { "read" },
            "name": name,
            "chunks": chunks,
            "ended": ended,
        })
    }

    async fn pump(&mut self, op: &Value) -> Value {
        let reader = op["reader"].as_str().expect("a reader");
        let event_type = op["type"].as_str().unwrap_or("task_changed");
        let count = op["count"].as_u64().expect("a count");
        let mut taken = Vec::new();
        for number in 1..=count {
            self.bus.emit(event_type, &json!({ "n": number }));
            let stream = self.streams.get_mut(reader).expect("an open stream");
            taken.extend(take(stream, Some(1), false).await.0);
        }
        json!({ "op": "pump", "reader": reader, "chunks": taken })
    }

    async fn head(&self) -> Value {
        let response = self.send("HEAD", "/api/events", LOOPBACK, &[]).await;
        let (parts, body) = response.into_parts();
        let bytes = to_bytes(body, 1 << 20).await.expect("a body");
        json!({
            "op": "head",
            "status": parts.status.as_u16(),
            // Axum puts `Content-Length: 0` on every HEAD answer and Python puts none, so the
            // recording leaves the length out.
            "head": head_of(&parts.headers, false),
            "body": String::from_utf8_lossy(&bytes),
            "subscribers": self.bus.subscriber_count(),
        })
    }

    async fn stats_route(&self) -> Value {
        let response = self
            .send("GET", "/api/system/sse-stats", LOOPBACK, &[])
            .await;
        let (parts, body) = response.into_parts();
        let bytes = to_bytes(body, 1 << 20).await.expect("a body");
        json!({
            "op": "stats_route",
            "status": parts.status.as_u16(),
            "content_type": header_text(&parts.headers, "content-type"),
            "body": String::from_utf8_lossy(&bytes),
        })
    }

    fn history(&self, op: &Value) -> Value {
        let mut events = self.bus.history_snapshot();
        if let Some(first) = op["first"].as_u64() {
            events.truncate(usize::try_from(first).expect("a count"));
        }
        if let Some(last) = op["last"].as_u64() {
            let keep = usize::try_from(last).expect("a count");
            events.drain(..events.len().saturating_sub(keep));
        }
        let entries: Vec<Value> = events
            .iter()
            .map(|event| json!([event.id, event.event_type, show(&event.serialized)]))
            .collect();
        json!({ "op": "history", "entries": entries })
    }
}

/// The scripts that one test replays. A script that no group names fails
/// `every_script_has_a_group`, so a new recording cannot be skipped by accident.
const GROUPS: [&str; 9] = [
    "replay",
    "last_event_id",
    "pressure",
    "limits",
    "payloads",
    "heartbeats",
    "latency",
    "schema",
    "http",
];

fn in_group(group: &str, script: &str) -> bool {
    match group {
        "replay" => matches!(
            script,
            "plain"
                | "replay_from_each_id"
                | "gap"
                | "ring_wrap"
                | "independent_queues"
                | "unsubscribe"
        ),
        "last_event_id" => script == "last_event_id_inputs",
        "pressure" => matches!(script, "backpressure" | "full_queue" | "several_slow"),
        "limits" => matches!(script, "oversize" | "by_type_cap" | "by_type_pool_name"),
        "payloads" => matches!(script, "payload_kinds" | "event_names"),
        "heartbeats" => matches!(script, "heartbeats" | "guard"),
        "latency" => matches!(
            script,
            "latency_flow" | "latency_gap_untimed" | "latency_math"
        ),
        "schema" => script.starts_with("schema_"),
        "http" => matches!(script, "head" | "stats_route"),
        _ => false,
    }
}

async fn replay_group(group: &str) {
    assert!(
        std::env::var_os(ENV_VAR).is_none(),
        "{ENV_VAR} is set. The vectors expect the default mode, so unset it."
    );
    let data = vectors::load("sse_bus").expect("load vectors");
    let mut replay = Replay::new();
    for script in data["scripts"].as_array().expect("scripts") {
        let name = script["name"].as_str().expect("a script name");
        if !in_group(group, name) {
            continue;
        }
        let mut world = World::new(script["env"].as_str());
        let mut shown = Vec::new();
        for op in script["ops"].as_array().expect("ops") {
            if let Some(out) = world.run(op).await {
                shown.push((op.clone(), out));
            }
        }
        let want = script["out"].as_array().expect("out");
        replay.check(
            &format!("{name}: how many ops show something"),
            &json!(name),
            &json!(shown.len()),
            &json!(want.len()),
        );
        for (index, ((op, got), want)) in shown.iter().zip(want).enumerate() {
            replay.check(&format!("{name} out[{index}]"), op, got, want);
        }
    }
    replay.finish(&format!("sse_bus {group}"));
}

#[tokio::test(start_paused = true)]
async fn replay_and_ids_match_python() {
    replay_group("replay").await;
}

#[tokio::test(start_paused = true)]
async fn last_event_id_inputs_match_python() {
    replay_group("last_event_id").await;
}

#[tokio::test(start_paused = true)]
async fn backpressure_matches_python() {
    replay_group("pressure").await;
}

#[tokio::test(start_paused = true)]
async fn size_and_cardinality_limits_match_python() {
    replay_group("limits").await;
}

#[tokio::test(start_paused = true)]
async fn payloads_and_names_match_python() {
    replay_group("payloads").await;
}

#[tokio::test(start_paused = true)]
async fn heartbeats_and_the_token_guard_match_python() {
    replay_group("heartbeats").await;
}

#[tokio::test(start_paused = true)]
async fn latency_stats_match_python() {
    replay_group("latency").await;
}

#[tokio::test(start_paused = true)]
async fn schema_modes_match_python() {
    replay_group("schema").await;
}

#[tokio::test(start_paused = true)]
async fn head_and_the_stats_route_match_python() {
    replay_group("http").await;
}

#[test]
fn every_script_has_a_group() {
    let data = vectors::load("sse_bus").expect("load vectors");
    for script in data["scripts"].as_array().expect("scripts") {
        let name = script["name"].as_str().expect("a script name");
        let owners = GROUPS.iter().filter(|group| in_group(group, name)).count();
        assert_eq!(owners, 1, "the script {name} belongs to {owners} groups");
    }
}
