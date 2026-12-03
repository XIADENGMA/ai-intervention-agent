//! Something that listens on a port of the loopback: `GET /api/health` gets a canned answer, and
//! every other path gets a 404.
//!
//! It is the `_Program` of `tests/test_web_ui_identity_check_r856.py`. The answer can change from
//! one health request to the next, for the tests that need a Web UI that comes up between two
//! looks. The lease calls are written to a list of their own: Python stubs the lease keeper in
//! those tests and so counts only what the identity check sends, and here the keeper is real.

use std::io::ErrorKind;
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use super::http;

/// How often the accept loop looks at its stop flag.
const ACCEPT_POLL: Duration = Duration::from_millis(2);

/// `_ok(**extra)`: `{"status": "ok"}` and the extra keys.
pub fn ok_body(extra: &serde_json::Value) -> Vec<u8> {
    let mut body = serde_json::json!({"status": "ok"});
    if let (Some(into), Some(from)) = (body.as_object_mut(), extra.as_object()) {
        for (key, value) in from {
            into.insert(key.clone(), value.clone());
        }
    }
    body.to_string().into_bytes()
}

/// One answer to `GET /api/health`.
#[derive(Clone)]
pub struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
    /// The `Content-Type` header, or none.
    pub kind: Option<String>,
}

impl Answer {
    pub fn new(status: u16, body: impl Into<Vec<u8>>, kind: Option<&str>) -> Self {
        Self {
            status,
            body: body.into(),
            kind: kind.map(str::to_owned),
        }
    }
}

/// What the two lease routes answer. A program that is not told says 404, as a Web UI of a
/// release without leases does.
#[derive(Clone)]
struct LeaseAnswers {
    renew: Answer,
    release: Answer,
}

struct Shared {
    /// The answers to the health requests, in order. The last one stays.
    answers: Mutex<Vec<Answer>>,
    requests: Mutex<Vec<(String, String)>>,
    leases: Mutex<Vec<String>>,
    lease_hosts: Mutex<Vec<String>>,
    lease_answers: Mutex<LeaseAnswers>,
    stopping: AtomicBool,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The program on the port. It stops listening when it is dropped.
pub struct Program {
    pub port: u16,
    shared: Arc<Shared>,
}

impl Program {
    /// Listen on a free port and answer every health request with this answer.
    pub fn start(status: u16, body: impl Into<Vec<u8>>, kind: Option<&str>) -> Self {
        Self::start_on(0, status, body, kind)
    }

    /// [`Program::start`] on `port`, for a program that comes up on a port that was free before.
    pub fn start_on(port: u16, status: u16, body: impl Into<Vec<u8>>, kind: Option<&str>) -> Self {
        Self::start_at("127.0.0.1", port, status, body, kind)
    }

    /// [`Program::start_on`] on `host`, for a program that holds the wildcard or an IPv6 address.
    /// Port 0 takes a free port of that address.
    pub fn start_at(
        host: &str,
        port: u16,
        status: u16,
        body: impl Into<Vec<u8>>,
        kind: Option<&str>,
    ) -> Self {
        let listener = TcpListener::bind((host, port)).expect("bind the program");
        let port = listener.local_addr().expect("address").port();
        listener.set_nonblocking(true).expect("non-blocking accept");
        let shared = Arc::new(Shared {
            answers: Mutex::new(vec![Answer::new(status, body, kind)]),
            requests: Mutex::new(Vec::new()),
            leases: Mutex::new(Vec::new()),
            lease_hosts: Mutex::new(Vec::new()),
            lease_answers: Mutex::new(LeaseAnswers {
                renew: Answer::new(404, b"", None),
                release: Answer::new(404, b"", None),
            }),
            stopping: AtomicBool::new(false),
        });
        let accepting = Arc::clone(&shared);
        std::thread::spawn(move || accept_loop(&listener, &accepting));
        Self { port, shared }
    }

    /// A program that answers `{"status": "ok"}` with the given extra keys, as the Web UI does.
    pub fn web_ui(extra: &serde_json::Value) -> Self {
        Self::start(200, ok_body(extra), Some("application/json"))
    }

    /// [`Program::web_ui`] on `port`.
    pub fn web_ui_on(port: u16, extra: &serde_json::Value) -> Self {
        Self::start_on(port, 200, ok_body(extra), Some("application/json"))
    }

    /// The answer to the health requests after the ones that came before.
    #[must_use]
    pub fn then(self, status: u16, body: impl Into<Vec<u8>>, kind: Option<&str>) -> Self {
        locked(&self.shared.answers).push(Answer::new(status, body, kind));
        self
    }

    /// What the lease routes answer: the renewal first, then the release.
    #[must_use]
    pub fn with_leases(self, renew: Answer, release: Answer) -> Self {
        *locked(&self.shared.lease_answers) = LeaseAnswers { renew, release };
        self
    }

    /// The `Host` header of each lease call, in order.
    pub fn lease_hosts(&self) -> Vec<String> {
        locked(&self.shared.lease_hosts).clone()
    }

    /// `other.requests`: the method and the path of every request, the lease calls aside.
    pub fn requests(&self) -> Vec<(String, String)> {
        locked(&self.shared.requests).clone()
    }

    /// The lease calls, as `METHOD path`.
    pub fn lease_calls(&self) -> Vec<String> {
        locked(&self.shared.leases).clone()
    }

    /// How many health requests came in.
    pub fn health_requests(&self) -> usize {
        self.requests()
            .iter()
            .filter(|(_, path)| path == "/api/health")
            .count()
    }
}

impl Drop for Program {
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
    let (method, path) = (request.method.as_str(), request.path.as_str());
    if method == "POST" && (path == "/api/lease" || path == "/api/lease/release") {
        locked(&shared.leases).push(format!("{method} {path}"));
        locked(&shared.lease_hosts).push(request.host.clone().unwrap_or_default());
        let given = {
            let answers = locked(&shared.lease_answers);
            if path == "/api/lease" {
                answers.renew.clone()
            } else {
                answers.release.clone()
            }
        };
        http::reply(stream, given.status, given.kind.as_deref(), &given.body);
        return;
    }
    // The health request is counted under the lock, so that the nth request gets the nth answer
    // even when two arrive together.
    let mut seen = locked(&shared.requests);
    seen.push((method.to_owned(), path.to_owned()));
    if path == "/api/health" {
        let nth = seen
            .iter()
            .filter(|(_, other)| other == "/api/health")
            .count()
            - 1;
        drop(seen);
        let given = {
            let answers = locked(&shared.answers);
            answers[nth.min(answers.len() - 1)].clone()
        };
        http::reply(stream, given.status, given.kind.as_deref(), &given.body);
    } else {
        drop(seen);
        http::reply(stream, 404, None, b"");
    }
}
