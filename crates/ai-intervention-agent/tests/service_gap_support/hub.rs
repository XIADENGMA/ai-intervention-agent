//! A Web UI for the lease keeper: the two lease routes answer from a script, and every call is
//! written down with its JSON body.
//!
//! It is the `Hub` of `tests/test_web_ui_lease_keeper.py`. A script entry is an answer, or a
//! hang-up where the Python script has an exception such as `httpx.ConnectError`: the client sees
//! a connection that closed before it got an answer.

use std::io::ErrorKind;
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use ai_intervention_agent::mcp::web_client::Target;
use serde_json::Value;

use super::http;
use super::program::Answer;
use super::target_on;

/// How often the accept loop looks at its stop flag.
const ACCEPT_POLL: Duration = Duration::from_millis(2);

/// What the Web UI does with one call.
#[derive(Clone)]
pub enum Outcome {
    Reply(Answer),
    HangUp,
}

impl Outcome {
    /// A 200 answer with this JSON body.
    pub fn ok(body: &Value) -> Self {
        Self::status(200, body)
    }

    /// An answer with this status and JSON body.
    pub fn status(status: u16, body: &Value) -> Self {
        Self::text(status, &body.to_string())
    }

    /// An answer with this status and a body that is sent as it is, under a JSON content type.
    pub fn text(status: u16, body: &str) -> Self {
        Self::Reply(Answer::new(status, body, Some("application/json")))
    }

    /// An answer of 404 with no body: the Web UI of a release without lease routes.
    pub fn not_found() -> Self {
        Self::Reply(Answer::new(404, b"", None))
    }
}

/// One call that reached the Web UI: the path and the JSON body.
#[derive(Debug, Clone, PartialEq)]
pub struct Call {
    pub path: String,
    pub body: Value,
}

struct Shared {
    /// The answers to the renewals, in order. The last one stays.
    renewals: Mutex<Vec<Outcome>>,
    release: Mutex<Outcome>,
    calls: Mutex<Vec<Call>>,
    stopping: AtomicBool,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The Web UI on a port of the loopback. It stops listening when it is dropped.
pub struct Hub {
    pub port: u16,
    shared: Arc<Shared>,
}

impl Hub {
    /// A Web UI that takes every lease, and answers a release with no lease left and an exit.
    pub fn start() -> Self {
        Self::start_on(0)
    }

    /// [`Hub::start`] on `port`, for a Web UI that comes up where none was.
    pub fn start_on(port: u16) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", port)).expect("bind the hub");
        let port = listener.local_addr().expect("address").port();
        listener.set_nonblocking(true).expect("non-blocking accept");
        let shared = Arc::new(Shared {
            renewals: Mutex::new(vec![Outcome::ok(
                &serde_json::json!({"status": "ok", "leases": 1}),
            )]),
            release: Mutex::new(Outcome::ok(
                &serde_json::json!({"status": "ok", "leases": 0, "exiting": true}),
            )),
            calls: Mutex::new(Vec::new()),
            stopping: AtomicBool::new(false),
        });
        let accepting = Arc::clone(&shared);
        std::thread::spawn(move || accept_loop(&listener, &accepting));
        Self { port, shared }
    }

    /// The Web UI as the keeper is given it.
    pub fn target(&self) -> Target {
        target_on("127.0.0.1", self.port)
    }

    /// What the renewals get, one entry for each call. The last entry stays for the calls after.
    pub fn renewals_say(&self, script: Vec<Outcome>) {
        assert!(!script.is_empty(), "a script has an entry");
        *locked(&self.shared.renewals) = script;
    }

    /// What a release gets.
    pub fn release_says(&self, outcome: Outcome) {
        *locked(&self.shared.release) = outcome;
    }

    /// Every call so far, in order.
    pub fn calls(&self) -> Vec<Call> {
        locked(&self.shared.calls).clone()
    }

    /// How many calls came to `path`.
    pub fn count(&self, path: &str) -> usize {
        locked(&self.shared.calls)
            .iter()
            .filter(|call| call.path == path)
            .count()
    }

    pub fn renewals(&self) -> usize {
        self.count("/api/lease")
    }

    pub fn releases(&self) -> usize {
        self.count("/api/lease/release")
    }

    /// Stop listening and wait until the port refuses a connection.
    pub async fn go_away(self) {
        let port = self.port;
        drop(self);
        super::eventually(|| !super::listens(port)).await;
    }
}

impl Drop for Hub {
    fn drop(&mut self) {
        self.shared.stopping.store(true, Ordering::SeqCst);
    }
}

fn accept_loop(listener: &TcpListener, shared: &Arc<Shared>) {
    while !shared.stopping.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((mut stream, _)) => {
                let shared = Arc::clone(shared);
                std::thread::spawn(move || {
                    let Some(request) = http::read_request(&mut stream) else {
                        return;
                    };
                    answer(&mut stream, &request, &shared);
                });
            }
            Err(error) if error.kind() == ErrorKind::WouldBlock => {
                std::thread::sleep(ACCEPT_POLL);
            }
            Err(_) => break,
        }
    }
}

fn answer(stream: &mut std::net::TcpStream, request: &http::Request, shared: &Arc<Shared>) {
    let path = request.path.as_str();
    if request.method != "POST" || (path != "/api/lease" && path != "/api/lease/release") {
        http::reply(stream, 404, None, b"");
        return;
    }
    let outcome = {
        // The call is written down and the answer is chosen under one lock, so that the nth call
        // gets the nth entry of the script even when two come together.
        let mut calls = locked(&shared.calls);
        calls.push(Call {
            path: path.to_owned(),
            body: serde_json::from_slice(&request.body).unwrap_or(Value::Null),
        });
        if path == "/api/lease/release" {
            locked(&shared.release).clone()
        } else {
            let mut script = locked(&shared.renewals);
            if script.len() > 1 {
                script.remove(0)
            } else {
                script[0].clone()
            }
        }
    };
    match outcome {
        Outcome::Reply(given) => {
            http::reply(stream, given.status, given.kind.as_deref(), &given.body)
        }
        // The stream closes when the thread lets go of it.
        Outcome::HangUp => {}
    }
}
