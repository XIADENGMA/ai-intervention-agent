//! Replays `contract/vectors/notify_bark_wire.json.gz`: what the Python Bark channel sends to a
//! capture server, case by case. Each case scripts the answers of its server (a status, a body,
//! a delay, a hold, or no answer) and a list of steps. The steps run here against a capture
//! server of the same kind, and its log must be the same: method, path, the headers that are
//! kept, and the body, byte for byte.
//!
//! The servers use real sockets and real time. A paused clock would fire the timers of the
//! client before the bytes arrive.

use std::collections::{HashMap, VecDeque};
use std::fmt::Write as _;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use ai_intervention_agent::clock::SystemClock;
use ai_intervention_agent::config::NotificationConfig;
use ai_intervention_agent::notify::models::{NotificationEvent, NotificationTrigger};
use ai_intervention_agent::notify::providers::NotificationProvider;
use ai_intervention_agent::notify::providers::bark::BarkNotificationProvider;
use ai_intervention_agent::notify::settings::SettingsHandle;
use aiia_contract::vectors::{self, Replay};
use futures_util::stream::{self, StreamExt};
use serde_json::{Map, Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Semaphore, watch};
use tokio::task::JoinHandle;

/// How long a step waits for a server before the case is called broken.
const STEP_TIMEOUT: Duration = Duration::from_secs(20);

/// Cases whose recorded answer needs a request to end inside a limit of 100 ms: the limit of a
/// withdrawal is lifted to that floor, and the server answers after 20 ms. A client that is right
/// still misses a limit like that now and then on a machine that stalls (a Linux container with
/// 3 CPUs and 3 busy loops: 5 runs of 20). So a mismatch in these cases is run again, up to
/// `TRIES` runs in all, and the number of runs is part of the report of a failure.
///
/// The retry is sound for a case only when a defect of the client shows in every run and only the
/// machine is unsteady. A defect that shows in some runs would pass with a chance of one in
/// `TRIES` powers. Each entry says the group and the name of the case.
///
/// This case also cannot tell a floor of 100 ms from one of 50 ms, because the server answers
/// after 20 ms in both. The floor itself is pinned by the unit tests of `providers/bark.rs`.
const TIGHT_CASES: [(&str, &str); 1] = [("retract", "delete-time-limit-below-the-floor")];
const TRIES: usize = 5;

/// The request headers that the log keeps, in this order.
const LOGGED_HEADERS: [&str; 5] = [
    "host",
    "content-type",
    "user-agent",
    "content-length",
    "authorization",
];

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("test state")
}

fn free_port() -> u16 {
    std::net::TcpListener::bind(("127.0.0.1", 0))
        .expect("bind a free port")
        .local_addr()
        .expect("local address")
        .port()
}

fn from_hex(text: &str) -> Vec<u8> {
    (0..text.len() / 2)
        .map(|index| u8::from_str_radix(&text[2 * index..2 * index + 2], 16).expect("hex byte"))
        .collect()
}

/// One scripted answer of a capture server.
struct Reply {
    status: u16,
    content_type: Option<String>,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    hold: bool,
    delay: Duration,
    stall: bool,
    abort: bool,
}

impl Reply {
    fn parse(value: &Value) -> Self {
        let body = match value.get("body_hex").and_then(Value::as_str) {
            Some(hex) => from_hex(hex),
            None => value
                .get("body")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .as_bytes()
                .to_vec(),
        };
        Self {
            status: value
                .get("status")
                .and_then(Value::as_u64)
                .and_then(|status| u16::try_from(status).ok())
                .unwrap_or(200),
            content_type: value
                .get("content_type")
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .map(str::to_owned),
            headers: value
                .get("headers")
                .and_then(Value::as_object)
                .map(|headers| {
                    headers
                        .iter()
                        .map(|(name, text)| {
                            (name.clone(), text.as_str().unwrap_or_default().to_owned())
                        })
                        .collect()
                })
                .unwrap_or_default(),
            body,
            hold: flag(value, "hold"),
            delay: Duration::from_secs_f64(
                value.get("delay").and_then(Value::as_f64).unwrap_or(0.0),
            ),
            stall: flag(value, "stall"),
            abort: flag(value, "abort"),
        }
    }

    /// What a server says when its script has run out.
    fn fallback() -> Self {
        Self::parse(&json!({
            "status": 200,
            "content_type": "application/json",
            "body": "{\"code\":200,\"message\":\"success\"}",
        }))
    }
}

fn flag(value: &Value, name: &str) -> bool {
    value.get(name).and_then(Value::as_bool).unwrap_or(false)
}

struct ServerState {
    replies: Mutex<VecDeque<Reply>>,
    requests: Mutex<Vec<Value>>,
    arrived: watch::Sender<usize>,
    /// One permit lets one held request answer.
    gate: Semaphore,
}

/// A server on a loopback port that logs each request and answers as scripted.
struct Capture {
    port: u16,
    state: Arc<ServerState>,
    accept: JoinHandle<()>,
}

impl Capture {
    /// Start listening now, or after `start_after` when that is not zero.
    fn start(replies: &Value, start_after: Duration) -> Self {
        let state = Arc::new(ServerState {
            replies: Mutex::new(
                replies
                    .as_array()
                    .map(|items| items.iter().map(Reply::parse).collect())
                    .unwrap_or_default(),
            ),
            requests: Mutex::new(Vec::new()),
            arrived: watch::channel(0).0,
            gate: Semaphore::new(0),
        });
        let (bound, port) = if start_after.is_zero() {
            let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("bind");
            listener.set_nonblocking(true).expect("non-blocking");
            let port = listener.local_addr().expect("local address").port();
            (Some(listener), port)
        } else {
            (None, free_port())
        };
        let shared = Arc::clone(&state);
        let accept = tokio::spawn(async move {
            let listener = match bound {
                Some(listener) => TcpListener::from_std(listener),
                None => {
                    tokio::time::sleep(start_after).await;
                    TcpListener::bind(("127.0.0.1", port)).await
                }
            };
            let Ok(listener) = listener else { return };
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(serve(Arc::clone(&shared), stream));
            }
        });
        Self {
            port,
            state,
            accept,
        }
    }

    async fn wait_requests(&self, count: usize) {
        let mut arrived = self.state.arrived.subscribe();
        tokio::time::timeout(STEP_TIMEOUT, arrived.wait_for(|seen| *seen >= count))
            .await
            .unwrap_or_else(|_| panic!("fewer than {count} requests arrived"))
            .expect("the server is alive");
    }

    fn release(&self, count: usize) {
        self.state.gate.add_permits(count);
    }

    fn log(&self) -> Vec<Value> {
        locked(&self.state.requests).clone()
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.accept.abort();
        self.state.gate.add_permits(10_000);
    }
}

/// Read one request: the request line, the headers and as many body bytes as the length says.
async fn read_request(stream: &mut TcpStream) -> Option<Value> {
    let mut buffer = Vec::new();
    let mut chunk = [0_u8; 8192];
    let head_end = loop {
        if let Some(found) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            break found;
        }
        let read = stream.read(&mut chunk).await.ok()?;
        if read == 0 {
            return None;
        }
        buffer.extend_from_slice(&chunk[..read]);
    };
    let head = String::from_utf8_lossy(&buffer[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut request_line = lines.next()?.splitn(3, ' ');
    let method = request_line.next()?.to_owned();
    let target = request_line.next()?.to_owned();
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_owned()))
        .collect();
    let length = headers
        .iter()
        .find(|(name, _)| name == "content-length")
        .and_then(|(_, value)| value.parse::<usize>().ok())
        .unwrap_or(0);
    let mut body = buffer[head_end + 4..].to_vec();
    while body.len() < length {
        let read = stream.read(&mut chunk).await.ok()?;
        if read == 0 {
            return None;
        }
        body.extend_from_slice(&chunk[..read]);
    }
    body.truncate(length);

    let mut kept = Map::new();
    for wanted in LOGGED_HEADERS {
        if let Some((_, value)) = headers.iter().find(|(name, _)| name == wanted) {
            kept.insert(wanted.to_owned(), Value::from(value.as_str()));
        }
    }
    Some(json!({
        "method": method,
        "path": target,
        "headers": kept,
        "body": String::from_utf8_lossy(&body),
    }))
}

async fn write_reply(stream: &mut TcpStream, reply: &Reply) -> std::io::Result<()> {
    // A stalled answer promises more bytes than it sends.
    let promised = reply.body.len() + if reply.stall { 100 } else { 0 };
    let mut head = format!("HTTP/1.1 {} Reply\r\n", reply.status);
    if let Some(content_type) = &reply.content_type {
        let _ = write!(head, "Content-Type: {content_type}\r\n");
    }
    for (name, value) in &reply.headers {
        let _ = write!(head, "{name}: {value}\r\n");
    }
    let _ = write!(
        head,
        "Content-Length: {promised}\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(&reply.body).await?;
    stream.flush().await
}

async fn serve(state: Arc<ServerState>, mut stream: TcpStream) {
    let Some(request) = read_request(&mut stream).await else {
        return;
    };
    let reply = {
        let mut replies = locked(&state.replies);
        let reply = replies.pop_front().unwrap_or_else(Reply::fallback);
        locked(&state.requests).push(request);
        reply
    };
    state.arrived.send_modify(|count| *count += 1);
    if reply.hold
        && let Ok(Ok(permit)) = tokio::time::timeout(STEP_TIMEOUT, state.gate.acquire()).await
    {
        permit.forget();
    }
    if !reply.stall && !reply.delay.is_zero() {
        tokio::time::sleep(reply.delay).await;
    }
    if reply.abort {
        let _ = stream.shutdown().await;
        return;
    }
    let _ = write_reply(&mut stream, &reply).await;
    if reply.stall {
        tokio::time::sleep(reply.delay).await;
    }
}

fn replace_all(text: &str, pairs: &[(String, String)]) -> String {
    pairs
        .iter()
        .fold(text.to_owned(), |text, (from, to)| text.replace(from, to))
}

/// Replace text in every string and every key of `value`.
fn map_strings(value: &Value, pairs: &[(String, String)]) -> Value {
    match value {
        Value::String(text) => Value::String(replace_all(text, pairs)),
        Value::Array(items) => {
            Value::Array(items.iter().map(|item| map_strings(item, pairs)).collect())
        }
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(key, item)| (replace_all(key, pairs), map_strings(item, pairs)))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn section(values: &Value) -> NotificationConfig {
    serde_json::from_value(values.clone()).expect("section values")
}

fn event_from(fields: &Value) -> NotificationEvent {
    let mut event = NotificationEvent::new(
        fields["id"].as_str().expect("id"),
        fields["title"].as_str().expect("title"),
        fields["message"].as_str().expect("message"),
        NotificationTrigger::Immediate,
        fields["timestamp"].as_f64().expect("timestamp"),
    );
    event.metadata = fields["metadata"].as_object().expect("metadata").clone();
    event
}

/// What a send left behind: its verdict and the metadata of the event.
type Sent = (bool, Map<String, Value>);

/// Send an event and fold the patch of the channel into its metadata, as the manager does.
async fn deliver(provider: Arc<BarkNotificationProvider>, mut event: NotificationEvent) -> Sent {
    let delivery = provider.send(&event).await.expect("the channel answers");
    for (key, value) in delivery.metadata {
        event.metadata.insert(key, value);
    }
    (delivery.ok, event.metadata)
}

fn sent(ok: bool, metadata: Map<String, Value>) -> Value {
    json!({"ok": ok, "metadata": metadata})
}

struct Finished {
    got: Value,
    elapsed: Duration,
}

async fn run_case(case: &Value) -> Finished {
    let first = Capture::start(
        &case["replies"],
        Duration::from_secs_f64(case["late_server"].as_f64().unwrap_or(0.0)),
    );
    let second = (case["servers"].as_u64().unwrap_or(1) > 1)
        .then(|| Capture::start(&case["replies2"], Duration::ZERO));
    let dead = free_port();
    let mut marks = vec![
        (
            "@HOSTPORT1@".to_owned(),
            format!("127.0.0.1:{}", first.port),
        ),
        (
            "@BASE1@".to_owned(),
            format!("http://127.0.0.1:{}", first.port),
        ),
        ("@PORT1@".to_owned(), first.port.to_string()),
        ("@DEAD@".to_owned(), format!("http://127.0.0.1:{dead}")),
    ];
    let mut back = vec![
        (
            format!("http://127.0.0.1:{}", first.port),
            "@BASE1@".to_owned(),
        ),
        (
            format!("127.0.0.1:{}", first.port),
            "@HOSTPORT1@".to_owned(),
        ),
        (format!(":{}", first.port), ":@PORT1@".to_owned()),
    ];
    if let Some(second) = &second {
        marks.push((
            "@BASE2@".to_owned(),
            format!("http://127.0.0.1:{}", second.port),
        ));
        marks.push((
            "@HOSTPORT2@".to_owned(),
            format!("127.0.0.1:{}", second.port),
        ));
        back.push((
            format!("http://127.0.0.1:{}", second.port),
            "@BASE2@".to_owned(),
        ));
        back.push((
            format!("127.0.0.1:{}", second.port),
            "@HOSTPORT2@".to_owned(),
        ));
    }
    back.push((format!("http://127.0.0.1:{dead}"), "@DEAD@".to_owned()));

    let settings = SettingsHandle::new(section(&map_strings(&case["config"], &marks)));
    let provider = Arc::new(BarkNotificationProvider::new(
        settings.clone(),
        Arc::new(SystemClock::new()),
    ));
    let servers = [Some(&first), second.as_ref()];
    let mut background: HashMap<String, JoinHandle<Sent>> = HashMap::new();
    let mut results = Vec::new();
    let started = Instant::now();
    for step in case["steps"].as_array().expect("steps") {
        let server = |step: &Value| {
            let index = usize::try_from(step["server"].as_u64().unwrap_or(0)).unwrap_or(0);
            servers[index].expect("the case has this server")
        };
        let result = match step["op"].as_str().expect("op") {
            "send" => {
                let event = event_from(&map_strings(&step["event"], &marks));
                let (ok, metadata) = deliver(Arc::clone(&provider), event).await;
                sent(ok, metadata)
            }
            "spawn" => {
                let event = event_from(&map_strings(&step["event"], &marks));
                let name = step["name"].as_str().expect("name").to_owned();
                background.insert(name, tokio::spawn(deliver(Arc::clone(&provider), event)));
                Value::Null
            }
            "join" => {
                let name = step["name"].as_str().expect("name");
                let handle = background.remove(name).expect("a spawned send");
                let (ok, metadata) = tokio::time::timeout(STEP_TIMEOUT, handle)
                    .await
                    .expect("the send ends")
                    .expect("the send task");
                sent(ok, metadata)
            }
            "await_requests" => {
                let count = usize::try_from(step["count"].as_u64().expect("count")).expect("count");
                server(step).wait_requests(count).await;
                Value::Null
            }
            "release" => {
                let count = step["count"].as_u64().unwrap_or(1);
                server(step).release(usize::try_from(count).expect("count"));
                Value::Null
            }
            "sleep" => {
                tokio::time::sleep(Duration::from_secs_f64(
                    step["seconds"].as_f64().expect("seconds"),
                ))
                .await;
                Value::Null
            }
            "retract" => {
                let task = step["task"].as_str().expect("task");
                let limit = step["timeout"].as_f64().map(Duration::from_secs_f64);
                json!({"accepted": provider.retract(task, limit).await})
            }
            "retract_background" => {
                let task = step["task"].as_str().expect("task");
                provider
                    .retract_in_background(task)
                    .expect("inside a runtime");
                Value::Null
            }
            "wait_for_retractions" => {
                let limit = Duration::from_secs_f64(step["timeout"].as_f64().expect("timeout"));
                json!({"done": provider.wait_for_retractions(limit).await})
            }
            "set_config" => {
                settings.replace(section(&map_strings(&step["config"], &marks)));
                Value::Null
            }
            "close" => {
                provider.close();
                Value::Null
            }
            other => panic!("unknown step {other}"),
        };
        results.push(result);
    }
    let elapsed = started.elapsed();
    provider.close();
    let got = json!({
        "results": map_strings(&Value::Array(results), &back),
        "requests": map_strings(&Value::Array(first.log()), &back),
        "requests2": map_strings(
            &Value::Array(second.as_ref().map(Capture::log).unwrap_or_default()),
            &back,
        ),
    });
    Finished { got, elapsed }
}

/// The recorded request targets, as this client writes them. The `url` crate under `reqwest`
/// escapes `^` in a path and `'` in a query where `httpx` sends them raw, and the client turns
/// a backslash in a path into `%5C`. A server decodes both forms to the same text. Nothing else
/// differs, which the recorded cases show.
fn written_by_this_client(log: &Value) -> Value {
    let mut log = log.clone();
    for request in log.as_array_mut().into_iter().flatten() {
        let target = request["path"].as_str().expect("path").to_owned();
        let (path, query) = match target.split_once('?') {
            Some((path, query)) => (path, Some(query)),
            None => (target.as_str(), None),
        };
        let mut written = path.replace('^', "%5E").replace('\\', "%5C");
        if let Some(query) = query {
            written.push('?');
            written.push_str(&query.replace('\'', "%27"));
        }
        request["path"] = Value::from(written);
    }
    log
}

/// Whether two values read the same as JSON text, which is how `Replay::check` compares them.
fn same_text(left: &Value, right: &Value) -> bool {
    let (left, right) = (left.to_string(), right.to_string());
    left == right
}

/// Run every case of a group, `parallel` at a time, and compare each log with the recording.
async fn replay_group(group: &str, parallel: usize) {
    let data = vectors::load("notify_bark_wire").expect("load vectors");
    let cases = data["groups"][group]
        .as_array()
        .unwrap_or_else(|| panic!("vector group {group} is missing"));
    let mut finished: Vec<(usize, Finished)> = stream::iter(cases.iter().enumerate())
        .map(|(index, case)| async move { (index, run_case(case).await) })
        .buffer_unordered(parallel)
        .collect()
        .await;
    finished.sort_by_key(|(index, _)| *index);

    let tight: Vec<&str> = TIGHT_CASES
        .iter()
        .filter(|(of, _)| *of == group)
        .map(|(_, name)| *name)
        .collect();
    for name in &tight {
        assert!(
            cases.iter().any(|case| case["name"] == *name),
            "the recording has no case called {name} in the group {group}"
        );
    }
    let mut replay = Replay::new();
    for (index, mut done) in finished {
        let case = &cases[index];
        let want = json!({
            "results": case["results"],
            "requests": written_by_this_client(&case["requests"]),
            "requests2": written_by_this_client(&case["requests2"]),
        });
        let mut tries = 1;
        if tight.iter().any(|name| case["name"] == *name) {
            while !same_text(&done.got, &want) && tries < TRIES {
                done = run_case(case).await;
                tries += 1;
            }
            if tries > 1 {
                eprintln!("bark wire {group}: {} took {tries} runs", case["name"]);
            }
        }
        let input = json!({
            "name": case["name"],
            "config": case["config"],
            "steps": case["steps"],
            "runs": tries,
        });
        replay.check(&format!("bark wire {group}"), &input, &done.got, &want);
        if let Some(sleeps) = case["retry_sleeps"].as_array() {
            // A connection that fails is tried again after the waits that Python slept. A
            // refused connection costs no time, so the run takes about the sum of the waits.
            let waited: f64 = sleeps.iter().filter_map(Value::as_f64).sum();
            let elapsed = done.elapsed.as_secs_f64();
            let on_time = elapsed >= waited - 0.05 && elapsed <= waited + 1.0;
            replay.check(
                "bark wire retry waits",
                &json!({"name": case["name"], "waited": waited, "elapsed": elapsed}),
                &json!(on_time),
                &json!(true),
            );
        }
    }
    replay.finish(&format!("notify_bark_wire {group}"));
}

/// Python cannot cancel a send that is under way. Here a send can be dropped, and a drop must
/// not leave the push of a finished task on the phone.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_dropped_push_still_gets_its_delete() {
    let server = Capture::start(&json!([{"hold": true}]), Duration::ZERO);
    let config = section(&json!({
        "bark_enabled": true,
        "bark_url": format!("http://127.0.0.1:{}/push", server.port),
        "bark_device_key": "KEY123",
        "bark_retract": true,
        "bark_timeout": 3,
    }));
    let provider = Arc::new(BarkNotificationProvider::new(
        SettingsHandle::new(config),
        Arc::new(SystemClock::new()),
    ));
    let event = event_from(&json!({
        "id": "e1", "title": "Title", "message": "Body",
        "metadata": {"task_id": "t1"}, "timestamp": 1.0,
    }));
    let sending = tokio::spawn(deliver(Arc::clone(&provider), event));
    server.wait_requests(1).await;
    assert!(!provider.retract("t1", None).await, "nothing is owed yet");

    sending.abort();
    server.wait_requests(2).await;
    let log = server.log();
    assert_eq!(log[1]["path"], "/push");
    assert!(
        log[1]["body"]
            .as_str()
            .is_some_and(|body| body.contains("\"delete\":\"1\"")),
        "the second request is a delete: {}",
        log[1]["body"]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn payloads_match_python() {
    replay_group("payload", 16).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn answers_are_judged_as_python_judges_them() {
    replay_group("answers", 16).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn addresses_reach_the_server_as_python_sends_them() {
    replay_group("urls", 8).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn failures_end_as_python_ends_them() {
    replay_group("failures", 4).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn retractions_keep_the_order_of_python() {
    replay_group("retract", 4).await;
}
