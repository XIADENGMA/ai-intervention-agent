//! What the tests of the service manager share: a server that answers as a test tells it to, and a
//! capture of the lines that the manager and the keeper write.

// Every test crate compiles this file on its own and uses a part of it.
#![allow(dead_code)]

pub mod world;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use ai_intervention_agent::mcp::web_client::Target;
use axum::Router;
use axum::body::Body;
use axum::extract::State;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tracing::field::{Field, Visit};
use tracing::subscriber::DefaultGuard;
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};

/// The logger of `service_manager.py`, as a `tracing` target.
pub const MANAGER: &str = "ai_intervention_agent::service_manager";

/// The logger of `web_ui_lease_keeper.py`, as a `tracing` target.
pub const KEEPER: &str = "ai_intervention_agent::web_ui_lease_keeper";

pub fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

// ------------------------------------------------------------------------------ the log lines

pub type Lines = Arc<Mutex<Vec<Value>>>;

struct Capture {
    lines: Lines,
    loggers: &'static [&'static str],
}

/// The text of an event, and the cause of a `warning_once!` when it has one.
#[derive(Default)]
struct Message {
    text: String,
    once_cause: Option<String>,
}

impl Visit for Message {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        match field.name() {
            "message" => self.text = format!("{value:?}"),
            "once_cause" => self.once_cause = Some(format!("{value:?}")),
            _ => {}
        }
    }
}

impl<S: Subscriber> Layer<S> for Capture {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        if !self.loggers.contains(&event.metadata().target()) {
            return;
        }
        let level = match *event.metadata().level() {
            Level::ERROR => "error",
            Level::WARN => "warning",
            Level::INFO => "info",
            Level::DEBUG => "debug",
            Level::TRACE => "trace",
        };
        let mut message = Message::default();
        event.record(&mut message);
        let line = match message.once_cause {
            Some(cause) => json!([level, message.text, cause]),
            None => json!([level, message.text]),
        };
        locked(&self.lines).push(line);
    }
}

/// Keep the lines of these loggers until the guard is dropped. The capture follows the thread
/// that calls it, so a test that reads the lines runs on a runtime of one thread.
pub fn capture_lines(loggers: &'static [&'static str]) -> (Lines, DefaultGuard) {
    let lines: Lines = Arc::default();
    let subscriber = tracing_subscriber::registry().with(Capture {
        lines: Arc::clone(&lines),
        loggers,
    });
    (lines, tracing::subscriber::set_default(subscriber))
}

pub fn taken(lines: &Lines) -> Value {
    Value::Array(std::mem::take(&mut *locked(lines)))
}

// ------------------------------------------------------------------------------ the server

/// What the server answers.
#[derive(Clone, Debug)]
pub struct Canned {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// How long the server waits before it answers.
    pub delay: Duration,
}

impl Canned {
    pub fn new(status: u16, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: body.into(),
            delay: Duration::ZERO,
        }
    }
}

/// A request that reached the server.
#[derive(Clone, Debug)]
pub struct Seen {
    pub method: String,
    pub path: String,
    pub body: Vec<u8>,
}

struct Shared {
    canned: Mutex<Canned>,
    seen: Mutex<Vec<Seen>>,
}

/// A server on a free port that answers every request with what the test set, and keeps the
/// requests.
pub struct Scripted {
    pub port: u16,
    shared: Arc<Shared>,
    server: JoinHandle<()>,
}

impl Scripted {
    pub async fn start() -> Self {
        let shared = Arc::new(Shared {
            canned: Mutex::new(Canned::new(200, "")),
            seen: Mutex::new(Vec::new()),
        });
        let router = Router::new()
            .fallback(any_request)
            .with_state(Arc::clone(&shared));
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("address").port();
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        Self {
            port,
            shared,
            server,
        }
    }

    pub fn script(&self, canned: Canned) {
        *locked(&self.shared.canned) = canned;
    }

    pub fn answer(&self, status: u16, body: impl Into<Vec<u8>>) {
        self.script(Canned::new(status, body));
    }

    pub fn seen(&self) -> Vec<Seen> {
        locked(&self.shared.seen).clone()
    }

    pub fn target(&self) -> Target {
        target_at(self.port)
    }
}

impl Drop for Scripted {
    fn drop(&mut self) {
        self.server.abort();
    }
}

async fn any_request(State(shared): State<Arc<Shared>>, request: Request<Body>) -> Response {
    let (parts, body) = request.into_parts();
    let bytes = axum::body::to_bytes(body, usize::MAX)
        .await
        .unwrap_or_default();
    locked(&shared.seen).push(Seen {
        method: parts.method.to_string(),
        path: parts
            .uri
            .path_and_query()
            .map_or_else(|| parts.uri.path().to_owned(), ToString::to_string),
        body: bytes.to_vec(),
    });
    let canned = locked(&shared.canned).clone();
    if !canned.delay.is_zero() {
        tokio::time::sleep(canned.delay).await;
    }
    let mut response =
        Response::builder().status(StatusCode::from_u16(canned.status).expect("status"));
    for (name, value) in &canned.headers {
        response = response.header(name, value);
    }
    response.body(Body::from(canned.body)).expect("response")
}

/// A port that nobody listens on.
///
/// The number is below the range of ephemeral ports of every system (macOS and Windows start at
/// 49152, Linux at 32768), so the `bind(0)` of another test never hands it out between the check
/// and the use. A port that was only free a moment ago, taken from that range, can be taken by
/// such a test, and then the check for a dead port finds a server. It is also below the range of
/// the port helper of the tests (`ports`: 20000 to 29999), so it is never a number that another
/// test program holds for a child that is about to listen on it. A socket that is bound and
/// does not listen would hold the number, but macOS drops a connection to it without an answer,
/// so the client waits for its timeout instead of being refused.
pub fn dead_port() -> u16 {
    use std::sync::atomic::{AtomicU32, Ordering};
    static CALLS: AtomicU32 = AtomicU32::new(0);
    for _ in 0..500 {
        let call = CALLS.fetch_add(1, Ordering::Relaxed);
        let seed = std::process::id().wrapping_mul(2_654_435_761) ^ call.wrapping_mul(40_503);
        let port = u16::try_from(10_000 + seed % 10_000).expect("below 20000");
        if std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() {
            return port;
        }
    }
    panic!("no free port between 10000 and 20000");
}

/// A target on this computer at `port`, with the settings of a default configuration.
pub fn target_at(port: u16) -> Target {
    Target {
        host: "127.0.0.1".to_owned(),
        target_host: "127.0.0.1".to_owned(),
        port: i64::from(port),
        base_url: format!("http://127.0.0.1:{port}"),
        token: None,
        timeout: Duration::from_secs(30),
        max_retries: 0,
    }
}
