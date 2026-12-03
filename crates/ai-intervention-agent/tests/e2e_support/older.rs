//! A Web UI that says it is older than it is.
//!
//! No older build of the Rust Web UI exists, and a build holds its version in the binary. The
//! older Web UI of the stories is therefore the real Web UI process behind a thin front. The front
//! listens on the port that the MCP process uses and sends every request on to the real process.
//! It changes one thing: the `version` that `/api/health` names. It ends when the real process
//! ends, so that the port is free again as it is after an old process went away.

use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::{Request, State};
use axum::http::{StatusCode, header};
use axum::response::Response;
use serde_json::Value;
use tokio::sync::{Notify, mpsc};
use tokio_stream::wrappers::ReceiverStream;

/// The largest request body that the front passes on. A story sends small bodies.
const BODY_LIMIT: usize = 8 * 1024 * 1024;

/// How often the front looks whether the real Web UI still listens.
const WATCH: Duration = Duration::from_millis(100);

struct Front {
    behind: u16,
    version: String,
    http: reqwest::Client,
    seen: Mutex<Vec<String>>,
    stop: Notify,
}

/// The front, running on a runtime of its own in its own thread. Dropping it closes the port.
pub struct OlderFace {
    front: Arc<Front>,
    thread: Option<JoinHandle<()>>,
}

impl OlderFace {
    /// Listen on `port` and pass everything to the Web UI on `behind`. The port must be free and
    /// the Web UI on `behind` must listen already.
    pub fn start(port: u16, behind: u16, version: &str) -> Self {
        let listener =
            std::net::TcpListener::bind(("127.0.0.1", port)).expect("the port of the front");
        listener
            .set_nonblocking(true)
            .expect("a listener that does not block");
        let front = Arc::new(Front {
            behind,
            version: version.to_owned(),
            http: reqwest::Client::builder()
                .no_proxy()
                .build()
                .expect("a client for the front"),
            seen: Mutex::new(Vec::new()),
            stop: Notify::new(),
        });
        let shared = Arc::clone(&front);
        let thread = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("a runtime for the front");
            runtime.block_on(async {
                let listener = tokio::net::TcpListener::from_std(listener).expect("a listener");
                tokio::spawn(watch_the_real_web_ui(Arc::clone(&shared)));
                let router = Router::new()
                    .fallback(forward)
                    .with_state(Arc::clone(&shared));
                let serving = async {
                    let _ = axum::serve(listener, router).await;
                };
                tokio::select! {
                    () = serving => {}
                    () = shared.stop.notified() => {}
                }
            });
        });
        Self {
            front,
            thread: Some(thread),
        }
    }

    /// The requests that reached the front, as `METHOD /path`.
    pub fn requests(&self) -> Vec<String> {
        self.front
            .seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn count(&self, request: &str) -> usize {
        self.requests()
            .iter()
            .filter(|seen| *seen == request)
            .count()
    }
}

impl Drop for OlderFace {
    fn drop(&mut self) {
        self.front.stop.notify_one();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// End the front when nothing listens behind it any more.
async fn watch_the_real_web_ui(front: Arc<Front>) {
    while tokio::net::TcpStream::connect(("127.0.0.1", front.behind))
        .await
        .is_ok()
    {
        tokio::time::sleep(WATCH).await;
    }
    front.stop.notify_one();
}

fn plain(status: StatusCode) -> Response {
    let mut response = Response::new(Body::empty());
    *response.status_mut() = status;
    response
}

async fn forward(State(front): State<Arc<Front>>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    front
        .seen
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(format!("{} {}", parts.method, parts.uri.path()));
    let Ok(bytes) = axum::body::to_bytes(body, BODY_LIMIT).await else {
        return plain(StatusCode::BAD_REQUEST);
    };
    let target = parts.uri.path_and_query().map_or("/", |part| part.as_str());
    let mut upstream = front
        .http
        .request(
            parts.method.clone(),
            format!("http://127.0.0.1:{}{target}", front.behind),
        )
        .body(bytes);
    for (name, value) in &parts.headers {
        if name != header::HOST && name != header::CONTENT_LENGTH {
            upstream = upstream.header(name, value);
        }
    }
    let Ok(reply) = upstream.send().await else {
        return plain(StatusCode::BAD_GATEWAY);
    };
    let status = reply.status();
    let headers = reply.headers().clone();
    let body = if parts.uri.path() == "/api/health" {
        Body::from(with_older_version(reply, &front.version).await)
    } else {
        streamed(reply)
    };
    let mut response = Response::new(body);
    *response.status_mut() = status;
    for (name, value) in &headers {
        let own = name == header::CONTENT_LENGTH
            || name == header::TRANSFER_ENCODING
            || name == header::CONNECTION;
        if !own {
            response.headers_mut().append(name.clone(), value.clone());
        }
    }
    response
}

/// The body of the health answer with the other version in it. A body that is not a JSON object
/// goes through as it came.
async fn with_older_version(reply: reqwest::Response, version: &str) -> Bytes {
    let bytes = reply.bytes().await.unwrap_or_default();
    match serde_json::from_slice::<Value>(&bytes) {
        Ok(Value::Object(mut body)) => {
            body.insert("version".to_owned(), Value::String(version.to_owned()));
            Bytes::from(Value::Object(body).to_string())
        }
        _ => bytes,
    }
}

/// The body as it arrives, so that the event stream of the real Web UI stays a stream.
fn streamed(mut reply: reqwest::Response) -> Body {
    let (sender, receiver) = mpsc::channel::<Result<Bytes, std::io::Error>>(8);
    tokio::spawn(async move {
        while let Ok(Some(chunk)) = reply.chunk().await {
            if sender.send(Ok(chunk)).await.is_err() {
                break;
            }
        }
    });
    Body::from_stream(ReceiverStream::new(receiver))
}
