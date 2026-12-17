//! What the tests of the `gap-mcp` slice share.
//!
//! A scripted Web UI that can die and come back on its port, a provider that a test steers, the
//! rig that builds a tool service around them, and a reader for the lines that the code under test
//! writes to the log. The Python tests fake the HTTP client, the clock and the logger. A Rust test
//! talks to a real socket and reads the real log, so each helper here stands in for one of those
//! fakes.

// Every test crate compiles this file on its own and uses a part of it.
#![allow(dead_code)]

use std::collections::{HashMap, VecDeque};
use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::mcp::feedback::{
    CallContext, CallPeer, Cancel, CancelHandle, FeedbackParts, FeedbackService, Interrupt,
    Timings, ToolFailure,
};
use ai_intervention_agent::mcp::local_images::PassThrough;
use ai_intervention_agent::mcp::notifier::{NewTask, NewTaskNotifier};
use ai_intervention_agent::mcp::response::ContentBlock;
use ai_intervention_agent::mcp::web_client::{Target, WebClient};
use ai_intervention_agent::mcp::webui::{EnvLookup, WebUiError, WebUiProvider, target_from};
use axum::Router;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use futures_util::StreamExt;
use futures_util::future::BoxFuture;
use serde_json::{Map, Value, json};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};

pub fn ms(value: u64) -> Duration {
    Duration::from_millis(value)
}

/// A loopback port that nothing listens on.
pub fn closed_port() -> u16 {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("a port");
    listener.local_addr().expect("address").port()
}

pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn args(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

/// The one text block of an answer.
pub fn text(content: &[ContentBlock]) -> String {
    match content {
        [ContentBlock::Text(text)] => text.clone(),
        other => panic!("expected one text block, got {other:?}"),
    }
}

/// The clocks of the wait, shortened so that a test does not sit through seconds.
pub fn fast() -> Timings {
    Timings {
        poll_fast: ms(20),
        poll_safety_net: ms(30),
        keepalive: Duration::from_secs(20),
        fetch_retry_backoff: vec![0.0, 0.01],
        backend_min: 1,
        backend_buffer: 0,
        shutdown_close_budget: ms(1500),
        client_roots: Duration::from_secs(3),
        local_images: Duration::from_secs(20),
        post: Duration::from_secs(5),
        post_with_images: Duration::from_secs(15),
    }
}

// ---------------------------------------------------------------------------------------------
// The log
// ---------------------------------------------------------------------------------------------

/// One line of the log: the level, the target, the text and the fields that came with it.
#[derive(Clone, Debug)]
pub struct Line {
    pub level: Level,
    pub target: String,
    pub text: String,
    pub fields: Vec<(String, String)>,
}

impl Line {
    pub fn field(&self, name: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

#[derive(Default)]
struct Fields {
    message: String,
    fields: Vec<(String, String)>,
}

impl Visit for Fields {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.message = format!("{value:?}");
        } else {
            self.fields
                .push((field.name().to_owned(), format!("{value:?}")));
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message = value.to_owned();
        } else {
            self.fields
                .push((field.name().to_owned(), value.to_owned()));
        }
    }
}

struct Keep(Arc<Mutex<Vec<Line>>>);

impl<S: Subscriber> Layer<S> for Keep {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        let mut fields = Fields::default();
        event.record(&mut fields);
        lock(&self.0).push(Line {
            level: *event.metadata().level(),
            target: event.metadata().target().to_owned(),
            text: fields.message,
            fields: fields.fields,
        });
    }
}

/// The lines that the code of this thread writes while the value lives. A test runs on a runtime
/// of one thread, so the tasks it spawns write here too, and a test of another file or of the
/// same file cannot put a line in.
pub struct Log {
    lines: Arc<Mutex<Vec<Line>>>,
    _guard: tracing::subscriber::DefaultGuard,
}

impl Log {
    pub fn capture() -> Self {
        // A callsite that a thread without a subscriber meets first is switched off for all
        // threads when only one scoped subscriber exists at that moment. A subscriber that is
        // global keeps every callsite on, and each test still reads its own thread.
        static GLOBAL: std::sync::Once = std::sync::Once::new();
        GLOBAL.call_once(|| {
            let _ = tracing::subscriber::set_global_default(tracing_subscriber::registry());
        });
        let lines = Arc::new(Mutex::new(Vec::new()));
        let subscriber = tracing_subscriber::registry().with(Keep(Arc::clone(&lines)));
        Self {
            lines,
            _guard: tracing::subscriber::set_default(subscriber),
        }
    }

    pub fn lines(&self) -> Vec<Line> {
        lock(&self.lines).clone()
    }

    /// The lines whose text holds `needle`, in the order they were written.
    pub fn about(&self, needle: &str) -> Vec<Line> {
        self.lines()
            .into_iter()
            .filter(|line| line.text.contains(needle))
            .collect()
    }

    /// How many lines hold `needle`, read later and from anywhere, for example from a hook that
    /// the code under test calls.
    pub fn counter(&self, needle: &'static str) -> impl Fn() -> usize + Send + Sync + 'static {
        let lines = Arc::clone(&self.lines);
        move || {
            lock(&lines)
                .iter()
                .filter(|line| line.text.contains(needle))
                .count()
        }
    }

    /// Wait until `count` lines that hold `needle` exist, and return the last of them.
    pub async fn wait_for_count(&self, needle: &str, count: usize) -> Line {
        for _ in 0..1500 {
            let found = self.about(needle);
            if found.len() >= count {
                return found[count - 1].clone();
            }
            tokio::time::sleep(ms(5)).await;
        }
        panic!(
            "fewer than {count} lines with {needle:?} were logged: {:?}",
            self.lines()
                .iter()
                .map(|line| line.text.clone())
                .collect::<Vec<_>>()
        );
    }

    /// Wait until a line that holds `needle` exists. A test that reads a log of a task that
    /// runs on its own needs this.
    pub async fn wait_for(&self, needle: &str) -> Line {
        for _ in 0..1000 {
            if let Some(line) = self.about(needle).into_iter().next() {
                return line;
            }
            tokio::time::sleep(ms(10)).await;
        }
        panic!(
            "no line with {needle:?} was logged: {:?}",
            self.lines()
                .iter()
                .map(|line| line.text.clone())
                .collect::<Vec<_>>()
        );
    }
}

// ---------------------------------------------------------------------------------------------
// The Web UI
// ---------------------------------------------------------------------------------------------

/// What a route answers.
#[derive(Clone, Debug)]
pub enum Reply {
    Json(u16, Value),
    Text(u16, String),
    /// The raw bytes of the body, with a status.
    Bytes(u16, Vec<u8>),
    /// The head of an answer that promises a body, and a connection that breaks in the body.
    Broken,
}

impl Reply {
    fn respond(&self) -> Response {
        match self {
            Self::Json(status, value) => (
                StatusCode::from_u16(*status).expect("status"),
                [(header::CONTENT_TYPE, "application/json")],
                value.to_string(),
            )
                .into_response(),
            Self::Text(status, text) => (
                StatusCode::from_u16(*status).expect("status"),
                [(header::CONTENT_TYPE, "text/plain")],
                text.clone(),
            )
                .into_response(),
            Self::Bytes(status, bytes) => (
                StatusCode::from_u16(*status).expect("status"),
                [(header::CONTENT_TYPE, "application/json")],
                bytes.clone(),
            )
                .into_response(),
            Self::Broken => broken(),
        }
    }
}

/// What `GET /api/events` does.
#[derive(Clone, Debug)]
pub enum Events {
    /// Connect and stay, and pass on the events that the test sends.
    Hang,
    /// Connect, say nothing, and end the stream after the time.
    EndAfter(Duration),
    /// Answer the request late, then connect and stay.
    Delayed(Duration),
    /// Refuse with the status.
    Status(u16),
}

/// What `GET /api/tasks/{id}` says about every task.
#[derive(Clone, Debug)]
pub enum Tasks {
    /// The tasks that were posted. A task that is not there is a 404.
    Posted,
    Pending,
    Completed(Value),
    Missing,
    Broken,
    /// The task objects that the successive requests get. The last one repeats.
    Sequence(Vec<Value>),
}

/// What one `GET /api/tasks/{id}` does before it answers as the mode says.
#[derive(Clone, Debug)]
pub enum Get {
    /// Answer after the time.
    Slow(Duration),
    /// Send the head of the answer and break off the body, as a process that dies midway.
    Broken,
    /// Answer with this and not with the task.
    Reply(Reply),
}

/// One request that the Web UI got.
#[derive(Clone, Debug)]
pub struct Hit {
    /// Seconds since the Web UI started.
    pub at: f64,
    pub method: String,
    pub path: String,
    /// What follows the question mark, if anything does.
    pub query: Option<String>,
    /// The `X-API-Token` header, as it came.
    pub token: Option<String>,
    pub content_type: Option<String>,
}

pub struct Shared {
    pub posted: Mutex<Vec<Value>>,
    pub closed: Mutex<Vec<String>>,
    pub tasks: Mutex<HashMap<String, Value>>,
    pub hits: Mutex<Vec<Hit>>,
    pub overrides: Mutex<Vec<(String, String, Reply)>>,
    /// The token that the wall of this stand-in asks for, if it has a wall.
    pub wall: Mutex<Option<String>>,
    pub mode: Mutex<Tasks>,
    pub events: Mutex<Events>,
    pub subscribers: Mutex<Vec<mpsc::UnboundedSender<String>>>,
    pub post_delay: Mutex<Duration>,
    pub get_script: Mutex<VecDeque<Get>>,
    /// How many requests for a task came so far.
    pub task_gets: AtomicUsize,
    /// While it is `false`, a request for a task waits before it is answered.
    gate: watch::Sender<bool>,
    /// The seconds after the start at which the stream of events answered for the first time.
    stream_opened: Mutex<Option<f64>>,
    dead: watch::Sender<bool>,
    started: Instant,
}

/// A Web UI on a loopback port that a test can kill and bring back on the same port.
pub struct FakeUi {
    pub port: u16,
    pub shared: Arc<Shared>,
    server: Mutex<Option<JoinHandle<()>>>,
}

impl FakeUi {
    pub async fn start() -> Self {
        Self::start_on(0).await
    }

    /// Listen on `port`, or on a free one for 0. A port that a killed Web UI left needs a moment
    /// before it can be bound again.
    pub async fn start_on(port: u16) -> Self {
        let mut listener = None;
        for _ in 0..200 {
            match TcpListener::bind(("127.0.0.1", port)).await {
                Ok(bound) => {
                    listener = Some(bound);
                    break;
                }
                Err(_) => tokio::time::sleep(ms(25)).await,
            }
        }
        let listener = listener.expect("the port can be bound");
        let port = listener.local_addr().expect("address").port();
        let (dead, mut stop) = watch::channel(false);
        let shared = Arc::new(Shared {
            posted: Mutex::new(Vec::new()),
            closed: Mutex::new(Vec::new()),
            tasks: Mutex::new(HashMap::new()),
            hits: Mutex::new(Vec::new()),
            overrides: Mutex::new(Vec::new()),
            wall: Mutex::new(None),
            mode: Mutex::new(Tasks::Posted),
            events: Mutex::new(Events::Hang),
            subscribers: Mutex::new(Vec::new()),
            post_delay: Mutex::new(Duration::ZERO),
            get_script: Mutex::new(VecDeque::new()),
            task_gets: AtomicUsize::new(0),
            gate: watch::channel(true).0,
            stream_opened: Mutex::new(None),
            dead,
            started: Instant::now(),
        });
        let router = Router::new()
            .fallback(handle)
            .with_state(Arc::clone(&shared));
        let server = tokio::spawn(async move {
            let stopped = async move {
                let _ = stop.wait_for(|dead| *dead).await;
            };
            let _ = axum::serve(listener, router)
                .with_graceful_shutdown(stopped)
                .await;
        });
        Self {
            port,
            shared,
            server: Mutex::new(Some(server)),
        }
    }

    pub fn alive(&self) -> bool {
        !*self.shared.dead.borrow()
    }

    /// The process is gone: the event streams end and the port is closed.
    pub async fn kill(&self) {
        self.shared.dead.send_replace(true);
        lock(&self.shared.subscribers).clear();
        let server = lock(&self.server).take();
        if let Some(server) = server {
            let _ = tokio::time::timeout(Duration::from_secs(5), server).await;
        }
    }

    pub fn posted(&self) -> Vec<Value> {
        lock(&self.shared.posted).clone()
    }

    pub fn closed(&self) -> Vec<String> {
        lock(&self.shared.closed).clone()
    }

    /// The task id of the `nth` posted task, once it was posted.
    pub async fn task_id(&self, nth: usize) -> String {
        for _ in 0..1000 {
            if let Some(post) = lock(&self.shared.posted).get(nth) {
                return post["task_id"].as_str().expect("task id").to_owned();
            }
            tokio::time::sleep(ms(10)).await;
        }
        panic!("task {nth} was never posted");
    }

    /// Mark the task as done with `result` and tell the listeners.
    pub fn complete(&self, task_id: &str, result: &Value, event: bool) {
        if let Some(task) = lock(&self.shared.tasks).get_mut(task_id) {
            task["status"] = json!("completed");
            task["result"] = result.clone();
        }
        if event {
            self.event(&json!({"task_id": task_id, "new_status": "completed"}));
        }
    }

    pub fn event(&self, body: &Value) {
        let line = format!("data: {body}\n\n");
        lock(&self.shared.subscribers).retain(|sender| sender.send(line.clone()).is_ok());
    }

    /// Answer `method` on every path that starts with `prefix` with `reply`.
    pub fn answer(&self, method: &str, prefix: &str, reply: Reply) {
        let mut overrides = lock(&self.shared.overrides);
        overrides.retain(|(m, p, _)| !(m == method && p == prefix));
        overrides.push((method.to_owned(), prefix.to_owned(), reply));
    }

    pub fn forget_answers(&self) {
        lock(&self.shared.overrides).clear();
    }

    /// Put a token wall in front of every route but `/api/health`, as a Web UI that listens
    /// beyond this computer has. No token is a `401` with `token_required`, and another token
    /// is a `401` with `invalid_token`. An empty text takes the wall away.
    pub fn wall(&self, token: &str) {
        *lock(&self.shared.wall) = (!token.is_empty()).then(|| token.to_owned());
    }

    /// The `X-API-Token` headers of such requests, in the order they came.
    pub fn tokens(&self, method: &str, prefix: &str) -> Vec<Option<String>> {
        lock(&self.shared.hits)
            .iter()
            .filter(|hit| hit.method == method && hit.path.starts_with(prefix))
            .map(|hit| hit.token.clone())
            .collect()
    }

    /// Every request that came, in the order they came.
    pub fn all_hits(&self) -> Vec<Hit> {
        lock(&self.shared.hits).clone()
    }

    pub fn reply_to_post(&self, status: u16, body: Value) {
        self.answer("POST", "/api/tasks", Reply::Json(status, body));
    }

    pub fn tasks_are(&self, mode: Tasks) {
        *lock(&self.shared.mode) = mode;
    }

    pub fn events_are(&self, events: Events) {
        *lock(&self.shared.events) = events;
    }

    pub fn delay_post_reply(&self, delay: Duration) {
        *lock(&self.shared.post_delay) = delay;
    }

    /// What the next requests for a task do, one step each, before they are answered as usual.
    pub fn script_gets(&self, steps: impl IntoIterator<Item = Get>) {
        lock(&self.shared.get_script).extend(steps);
    }

    /// From now on a request for a task is held until `release_task_gets`. The request counts
    /// at the moment it arrives.
    pub fn hold_task_gets(&self) {
        self.shared.gate.send_replace(false);
    }

    pub fn release_task_gets(&self) {
        self.shared.gate.send_replace(true);
    }

    /// How many requests came with `method` for a path that starts with `prefix`.
    pub fn hits(&self, method: &str, prefix: &str) -> usize {
        lock(&self.shared.hits)
            .iter()
            .filter(|hit| hit.method == method && hit.path.starts_with(prefix))
            .count()
    }

    /// The queries of such requests, in the order they came. A request without one adds `""`.
    pub fn queries(&self, method: &str, prefix: &str) -> Vec<String> {
        lock(&self.shared.hits)
            .iter()
            .filter(|hit| hit.method == method && hit.path.starts_with(prefix))
            .map(|hit| hit.query.clone().unwrap_or_default())
            .collect()
    }

    /// The seconds after the start at which such requests came.
    pub fn hit_times(&self, method: &str, prefix: &str) -> Vec<f64> {
        lock(&self.shared.hits)
            .iter()
            .filter(|hit| hit.method == method && hit.path.starts_with(prefix))
            .map(|hit| hit.at)
            .collect()
    }

    pub fn seconds(&self) -> f64 {
        self.shared.started.elapsed().as_secs_f64()
    }

    /// The seconds after the start at which the stream of events answered, the first time. A
    /// test that checks a cadence against the moment the stream opened reads it, so that a
    /// machine that is slow to connect does not move the window that the test looks at.
    pub fn stream_opened_at(&self) -> Option<f64> {
        *lock(&self.shared.stream_opened)
    }

    pub async fn until(&self, what: &str, mut condition: impl FnMut(&Self) -> bool) {
        for _ in 0..1000 {
            if condition(self) {
                return;
            }
            tokio::time::sleep(ms(10)).await;
        }
        panic!("{what} did not happen in time");
    }
}

async fn handle(State(shared): State<Arc<Shared>>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let bytes = axum::body::to_bytes(body, 1 << 22)
        .await
        .unwrap_or_default();
    let method = parts.method.as_str().to_owned();
    let path = parts.uri.path().to_owned();
    lock(&shared.hits).push(Hit {
        at: shared.started.elapsed().as_secs_f64(),
        method: method.clone(),
        path: path.clone(),
        query: parts.uri.query().map(str::to_owned),
        token: parts
            .headers
            .get("x-api-token")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned),
        content_type: parts
            .headers
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned),
    });

    let wall = lock(&shared.wall).clone();
    if let Some(wanted) = wall
        && path != "/api/health"
    {
        let sent = parts
            .headers
            .get("x-api-token")
            .and_then(|v| v.to_str().ok());
        match sent {
            Some(sent) if sent == wanted => {}
            Some(_) => {
                return close(
                    Reply::Json(401, json!({"success": false, "error": "invalid_token"})).respond(),
                );
            }
            None => {
                return close(
                    Reply::Json(401, json!({"success": false, "error": "token_required"}))
                        .respond(),
                );
            }
        }
    }

    let delay = *lock(&shared.post_delay);
    if method == "POST" && path == "/api/tasks" && !delay.is_zero() {
        // The task counts when it arrives, as it does for a Web UI that is slow to answer.
        if let Ok(post) = serde_json::from_slice::<Value>(&bytes) {
            lock(&shared.posted).push(post.clone());
            let id = post["task_id"].as_str().unwrap_or_default().to_owned();
            lock(&shared.tasks).insert(
                id.clone(),
                json!({"task_id": id, "status": "active", "prompt": post["prompt"]}),
            );
        }
        tokio::time::sleep(delay).await;
        return close(Reply::Json(200, json!({"success": true})).respond());
    }

    let forced = lock(&shared.overrides)
        .iter()
        .find(|(m, prefix, _)| *m == method && path.starts_with(prefix.as_str()))
        .map(|(_, _, reply)| reply.clone());
    if method == "POST"
        && path == "/api/tasks"
        && let Ok(post) = serde_json::from_slice::<Value>(&bytes)
    {
        lock(&shared.posted).push(post);
    }
    if let Some(reply) = forced {
        return close(reply.respond());
    }

    let segments: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    let response = match (method.as_str(), segments.as_slice()) {
        ("GET", ["api", "health"]) => Reply::Json(
            200,
            json!({"status": "ok", "version": env!("CARGO_PKG_VERSION")}),
        )
        .respond(),
        ("POST", ["api", "tasks"]) => {
            let post: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            let id = post["task_id"].as_str().unwrap_or_default().to_owned();
            lock(&shared.tasks).insert(
                id.clone(),
                json!({"task_id": id, "status": "active", "prompt": post["prompt"]}),
            );
            Reply::Json(200, json!({"success": true, "task_id": id})).respond()
        }
        ("GET", ["api", "tasks", id]) => {
            let nth = shared.task_gets.fetch_add(1, Ordering::SeqCst);
            let mut open = shared.gate.subscribe();
            let _ = open.wait_for(|open| *open).await;
            let step = lock(&shared.get_script).pop_front();
            match step {
                Some(Get::Slow(pause)) => tokio::time::sleep(pause).await,
                Some(Get::Broken) => return close(broken()),
                Some(Get::Reply(reply)) => return close(reply.respond()),
                None => {}
            }
            task(&shared, id, nth)
        }
        ("POST", ["api", "tasks", id, "close"]) => {
            lock(&shared.closed).push((*id).to_owned());
            lock(&shared.tasks).remove(*id);
            Reply::Json(200, json!({"success": true})).respond()
        }
        ("GET", ["api", "events"]) => events(&shared).await,
        ("POST", ["api", "lease"]) => {
            Reply::Json(200, json!({"status": "ok", "leases": 1})).respond()
        }
        ("POST", ["api", "lease", "release"]) => {
            Reply::Json(200, json!({"status": "ok", "leases": 0, "exiting": false})).respond()
        }
        _ => Reply::Json(404, json!({"success": false, "error": "not found"})).respond(),
    };
    close(response)
}

/// Every answer closes its connection, so that the next request opens a new one and meets a
/// closed port when the Web UI is gone.
fn close(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(header::CONNECTION, HeaderValue::from_static("close"));
    response
}

/// The head of an answer that promises a body and breaks the connection instead.
fn broken() -> Response {
    let body = Body::from_stream(futures_util::stream::once(async {
        Err::<String, io::Error>(io::Error::other("the process died"))
    }));
    (
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CONTENT_LENGTH, "64"),
        ],
        body,
    )
        .into_response()
}

fn task(shared: &Shared, id: &str, nth: usize) -> Response {
    let mode = lock(&shared.mode).clone();
    match mode {
        Tasks::Sequence(tasks) => {
            let task = tasks.get(nth).or_else(|| tasks.last()).cloned();
            match task {
                Some(task) => Reply::Json(200, json!({"success": true, "task": task})).respond(),
                None => Reply::Json(404, json!({"success": false})).respond(),
            }
        }
        Tasks::Posted => match lock(&shared.tasks).get(id) {
            Some(task) => Reply::Json(200, json!({"success": true, "task": task})).respond(),
            None => Reply::Json(404, json!({"success": false, "error": "not found"})).respond(),
        },
        Tasks::Pending => Reply::Json(
            200,
            json!({"success": true, "task": {"task_id": id, "status": "pending", "result": null}}),
        )
        .respond(),
        Tasks::Completed(result) => Reply::Json(
            200,
            json!({"success": true, "task": {"task_id": id, "status": "completed", "result": result}}),
        )
        .respond(),
        Tasks::Missing => Reply::Json(404, json!({"success": false})).respond(),
        Tasks::Broken => Reply::Json(500, json!({"success": false})).respond(),
    }
}

async fn events(shared: &Shared) -> Response {
    let mut events = lock(&shared.events).clone();
    if let Events::Delayed(pause) = events {
        tokio::time::sleep(pause).await;
        events = Events::Hang;
    }
    let first =
        futures_util::stream::once(async { Ok::<_, io::Error>(": connected\n\n".to_owned()) });
    if !matches!(events, Events::Status(_)) {
        lock(&shared.stream_opened).get_or_insert(shared.started.elapsed().as_secs_f64());
    }
    let body = match events {
        Events::Status(status) => {
            return Reply::Text(status, String::new()).respond();
        }
        Events::Delayed(_) => unreachable!("a delay is turned into a stay above"),
        Events::EndAfter(after) => {
            let rest = futures_util::stream::once(async move {
                tokio::time::sleep(after).await;
            })
            .filter_map(|()| async { None::<Result<String, io::Error>> });
            Body::from_stream(first.chain(rest))
        }
        Events::Hang => {
            let (sender, receiver) = mpsc::unbounded_channel::<String>();
            lock(&shared.subscribers).push(sender);
            let dead = shared.dead.subscribe();
            let rest = futures_util::stream::unfold(
                (receiver, dead),
                |(mut receiver, mut dead)| async move {
                    let next = tokio::select! {
                        _ = dead.wait_for(|dead| *dead) => None,
                        line = receiver.recv() => line,
                    };
                    next.map(|line| (Ok::<_, io::Error>(line), (receiver, dead)))
                },
            );
            Body::from_stream(first.chain(rest))
        }
    };
    ([(header::CONTENT_TYPE, "text/event-stream")], body).into_response()
}

// ---------------------------------------------------------------------------------------------
// The provider, the peer, the notifier and the rig
// ---------------------------------------------------------------------------------------------

/// What `ensure_running` does.
#[derive(Clone, Debug)]
pub enum Step {
    /// Say where the Web UI is. Nothing checks that something listens there.
    Pass,
    Fail(WebUiError),
    /// Never come back, as a start that hangs.
    Hang,
}

pub type Hook = Arc<dyn Fn() -> BoxFuture<'static, ()> + Send + Sync>;

/// A provider that a test steers. It never looks at the Web UI first, so a Web UI that is gone is
/// found by the call that posts the task, as in the Python tests that patch
/// `ensure_web_ui_running`.
pub struct Provider {
    config: Arc<ConfigHandle>,
    env: EnvLookup,
    step: Mutex<Step>,
    hook: Mutex<Option<Hook>>,
    pub ensured: AtomicUsize,
}

impl Provider {
    pub fn set(&self, step: Step) {
        *lock(&self.step) = step;
    }

    /// Run `hook` on every call of `ensure_running` that passes, as the start of a Web UI.
    pub fn on_ensure(&self, hook: Hook) {
        *lock(&self.hook) = Some(hook);
    }

    pub fn ensured(&self) -> usize {
        self.ensured.load(Ordering::SeqCst)
    }
}

impl WebUiProvider for Provider {
    fn target(&self) -> Result<Target, WebUiError> {
        target_from(self.config.as_ref(), self.env.as_ref())
    }

    fn ensure_running(&self) -> BoxFuture<'_, Result<Target, WebUiError>> {
        Box::pin(async move {
            self.ensured.fetch_add(1, Ordering::SeqCst);
            let step = lock(&self.step).clone();
            match step {
                Step::Pass => {
                    let hook = lock(&self.hook).clone();
                    if let Some(hook) = hook {
                        hook().await;
                    }
                    self.target()
                }
                Step::Fail(error) => Err(error),
                Step::Hang => std::future::pending().await,
            }
        })
    }

    fn release_lease(&self) -> BoxFuture<'_, Option<Value>> {
        Box::pin(async { None })
    }
}

/// A peer that writes down what the call tells the client.
#[derive(Default)]
pub struct RecordingPeer {
    pub logs: Mutex<Vec<(String, Map<String, Value>)>>,
    pub progress: Mutex<Vec<(f64, String)>>,
}

impl CallPeer for RecordingPeer {
    fn log_info(&self, message: &str, extra: Map<String, Value>) {
        lock(&self.logs).push((message.to_owned(), extra));
    }

    fn progress(&self, progress: f64, message: &str) {
        lock(&self.progress).push((progress, message.to_owned()));
    }

    fn client_roots(&self) -> BoxFuture<'_, Vec<std::path::PathBuf>> {
        Box::pin(async { Vec::new() })
    }
}

/// A notifier that writes down what it was asked to push and take back.
#[derive(Default)]
pub struct RecordingNotifier {
    pub new_tasks: Mutex<Vec<(String, String)>>,
    pub retracted: Mutex<Vec<String>>,
}

impl NewTaskNotifier for RecordingNotifier {
    fn new_task(&self, task: &NewTask<'_>) {
        lock(&self.new_tasks).push((task.task_id.to_owned(), task.message.to_owned()));
    }

    fn retract(&self, task_id: &str, _timeout: Option<Duration>) {
        lock(&self.retracted).push(task_id.to_owned());
    }

    fn wait_for_retractions(&self, _timeout: Duration) -> bool {
        true
    }
}

/// The tool service on the port of a Web UI.
pub struct Built {
    pub service: Arc<FeedbackService>,
    pub provider: Arc<Provider>,
    pub notifier: Arc<RecordingNotifier>,
    pub config: Arc<ConfigHandle>,
}

pub fn build(port: u16, timings: Timings, configure: impl FnOnce(&mut Config)) -> Built {
    let mut config = Config::default();
    config.web_ui.port = i64::from(port);
    config.web_ui.http_max_retries = 0;
    config.network_security.bind_interface = "127.0.0.1".to_owned();
    configure(&mut config);
    let config = Arc::new(ConfigHandle::new(config));
    let env: EnvLookup = Arc::new(|_| None);
    let http = WebClient::new().expect("client");
    let provider = Arc::new(Provider {
        config: Arc::clone(&config),
        env: Arc::clone(&env),
        step: Mutex::new(Step::Pass),
        hook: Mutex::new(None),
        ensured: AtomicUsize::new(0),
    });
    let notifier = Arc::new(RecordingNotifier::default());
    let service = FeedbackService::new(FeedbackParts {
        provider: provider.clone(),
        http,
        config: Arc::clone(&config),
        env,
        notifier: notifier.clone(),
        images: Arc::new(PassThrough),
        timings,
    });
    Built {
        service,
        provider,
        notifier,
        config,
    }
}

impl Built {
    /// One wait for a task, as the Python tests start it, with a call that nobody cancels.
    pub fn spawn_wait(&self, task_id: &str, timeout: i64) -> JoinHandle<Result<Value, Interrupt>> {
        let service = Arc::clone(&self.service);
        let task_id = task_id.to_owned();
        tokio::spawn(async move {
            service
                .wait_for_task_completion(&task_id, timeout, &CallContext::detached())
                .await
        })
    }

    /// A wait that the test can cancel.
    pub fn spawn_wait_cancellable(
        &self,
        task_id: &str,
        timeout: i64,
    ) -> (CancelHandle, JoinHandle<Result<Value, Interrupt>>) {
        let (handle, cancel) = Cancel::new();
        let ctx = CallContext {
            peer: Arc::new(RecordingPeer::default()),
            cancel,
        };
        let service = Arc::clone(&self.service);
        let task_id = task_id.to_owned();
        let wait = tokio::spawn(async move {
            service
                .wait_for_task_completion(&task_id, timeout, &ctx)
                .await
        });
        (handle, wait)
    }
}

/// A Web UI and a tool service that talks to it.
pub struct Rig {
    pub ui: FakeUi,
    pub service: Arc<FeedbackService>,
    pub provider: Arc<Provider>,
    pub notifier: Arc<RecordingNotifier>,
    pub config: Arc<ConfigHandle>,
    pub peer: Arc<RecordingPeer>,
}

impl Rig {
    pub async fn new() -> Self {
        Self::with(fast(), |_| {}).await
    }

    pub async fn with(timings: Timings, configure: impl FnOnce(&mut Config)) -> Self {
        let ui = FakeUi::start().await;
        let built = build(ui.port, timings, configure);
        Self {
            ui,
            service: built.service,
            provider: built.provider,
            notifier: built.notifier,
            config: built.config,
            peer: Arc::new(RecordingPeer::default()),
        }
    }

    pub fn ctx(&self) -> CallContext {
        CallContext {
            peer: self.peer.clone(),
            cancel: Cancel::never(),
        }
    }

    pub fn spawn(&self, arguments: Value) -> JoinHandle<Result<Vec<ContentBlock>, ToolFailure>> {
        let service = Arc::clone(&self.service);
        let ctx = self.ctx();
        let arguments = args(arguments);
        tokio::spawn(async move { service.interactive_feedback(&arguments, &ctx).await })
    }

    /// A call that the test can cancel.
    pub fn spawn_cancellable(
        &self,
        arguments: Value,
    ) -> (
        CancelHandle,
        JoinHandle<Result<Vec<ContentBlock>, ToolFailure>>,
    ) {
        let (handle, cancel) = Cancel::new();
        let ctx = CallContext {
            peer: self.peer.clone(),
            cancel,
        };
        let service = Arc::clone(&self.service);
        let arguments = args(arguments);
        let call =
            tokio::spawn(async move { service.interactive_feedback(&arguments, &ctx).await });
        (handle, call)
    }

    /// Make the tool service talk to another port. The Web UI itself stays where it is.
    pub fn point_at(&self, port: u16) {
        let mut config = (*self.config.snapshot()).clone();
        config.web_ui.port = i64::from(port);
        self.config.replace(config);
    }

    /// One call that no person has to answer: the Web UI refuses it, is gone, or the wait ends.
    pub async fn call(&self) -> Vec<ContentBlock> {
        self.call_with(json!({"message": "hello"}))
            .await
            .expect("the call returned content")
    }

    pub async fn call_with(&self, arguments: Value) -> Result<Vec<ContentBlock>, ToolFailure> {
        self.spawn(arguments).await.expect("the call did not panic")
    }

    pub async fn call_text(&self) -> String {
        text(&self.call().await)
    }

    /// One call that a person answers with `answer`.
    pub async fn answered(&self, answer: Value) -> Vec<ContentBlock> {
        let before = self.ui.posted().len();
        let call = self.spawn(json!({"message": "hello"}));
        let task_id = self.ui.task_id(before).await;
        self.ui.complete(&task_id, &answer, true);
        call.await
            .expect("the call did not panic")
            .expect("the call returned content")
    }

    pub fn counters(&self) -> Vec<(&'static str, u64)> {
        self.service.counters().snapshot().to_vec()
    }

    pub fn resubmit_prompt(&self) -> String {
        self.config.snapshot().feedback.resubmit_prompt.clone()
    }
}
