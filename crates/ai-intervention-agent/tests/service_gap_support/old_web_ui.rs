//! A stand-in for a Web UI of an older release, on a real port of the loopback.
//!
//! It plays the `OldWebUi` of `tests/test_an_older_web_ui_that_nobody_uses_is_replaced.py`
//! request for request. `GET /api/health` says `{"status": "ok", "version": ...}`, `GET /api/tasks`
//! lists the tasks as the real one does, and `POST /api/close` ends the program after a moment.
//! Every request is written to `requests`, except the two lease calls: Python stubs the lease
//! keeper in those tests, so a lease call never reaches the stand-in there. Here the keeper is real,
//! so the lease calls are counted on their own.
//!
//! It is a thread and a blocking socket, so that "stop listening before this answer goes out" is
//! exact: the port is closed when `stop` returns, and a handler may call `stop` before it writes.

use std::collections::VecDeque;
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};

/// How often the accept loop looks at its stop flag.
const ACCEPT_POLL: Duration = Duration::from_millis(2);

/// The version of the stand-in until a test sets another (`OLD` of the Python file).
pub const OLD: &str = "1.9.1";

/// The release that the Python tests give the MCP process (`OWN`).
pub const OWN: &str = "1.10.0";

/// The body of `GET /api/tasks` for `tasks` waiting tasks, with the counts that `counts` replace
/// (`task_list` of the Python file).
pub fn task_list(tasks: usize, counts: &[(&str, i64)]) -> Vec<u8> {
    let mut stats = json!({
        "total": tasks,
        "pending": tasks,
        "active": 0,
        "completed": 0,
        "max": 10,
    });
    for (name, value) in counts {
        stats[*name] = json!(value);
    }
    let listed: Vec<Value> = (0..tasks)
        .map(|n| json!({"task_id": format!("task-{n}"), "status": "pending"}))
        .collect();
    json!({"success": true, "tasks": listed, "stats": stats, "server_time": 0})
        .to_string()
        .into_bytes()
}

/// What the stand-in does with `POST /api/close`.
#[derive(Clone, Copy, Debug)]
pub enum Close {
    /// Answer with this status, `{"status": "success"}`, and end soon when the status is 200 and
    /// the stand-in `exits_on_close`.
    Answer(u16),
    /// Wait this long, then answer 200. The request of the caller runs out of time first.
    Slow(Duration),
    /// Cut the connection without an answer.
    Cut,
}

struct Shared {
    version: Mutex<Option<Value>>,
    health_answers: Mutex<VecDeque<(u16, Option<Value>)>>,
    tasks_answer: Mutex<Option<(u16, Vec<u8>)>>,
    close: Mutex<Close>,
    exits_on_close: AtomicBool,
    stops_after_health_requests: Mutex<Option<usize>>,
    requests: Mutex<Vec<(String, String)>>,
    lease_requests: Mutex<Vec<String>>,
    stopping: AtomicBool,
    closed: (Mutex<bool>, Condvar),
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    /// Close the port and wait until it is closed.
    fn stop(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        let (flag, signal) = &self.closed;
        let mut closed = locked(flag);
        while !*closed {
            let (next, timeout) = signal
                .wait_timeout(closed, Duration::from_secs(5))
                .unwrap_or_else(PoisonError::into_inner);
            closed = next;
            if timeout.timed_out() {
                break;
            }
        }
    }
}

/// The stand-in. It stops listening when it is dropped.
pub struct OldWebUi {
    pub port: u16,
    shared: Arc<Shared>,
}

impl OldWebUi {
    /// Listen on a free port and report `OLD`.
    pub fn start() -> Self {
        Self::on_port(0)
    }

    /// Listen on `port`, or on a free one for 0.
    pub fn on_port(port: u16) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", port)).expect("bind the stand-in");
        let port = listener.local_addr().expect("address").port();
        listener.set_nonblocking(true).expect("non-blocking accept");
        let shared = Arc::new(Shared {
            version: Mutex::new(Some(json!(OLD))),
            health_answers: Mutex::new(VecDeque::new()),
            tasks_answer: Mutex::new(None),
            close: Mutex::new(Close::Answer(200)),
            exits_on_close: AtomicBool::new(true),
            stops_after_health_requests: Mutex::new(None),
            requests: Mutex::new(Vec::new()),
            lease_requests: Mutex::new(Vec::new()),
            stopping: AtomicBool::new(false),
            closed: (Mutex::new(false), Condvar::new()),
        });
        let accepting = Arc::clone(&shared);
        std::thread::spawn(move || accept_loop(listener, &accepting));
        Self { port, shared }
    }

    /// The `version` of the health answer, or none at all for `None`.
    #[must_use]
    pub fn with_version(self, version: Option<Value>) -> Self {
        *locked(&self.shared.version) = version;
        self
    }

    /// The answer of `GET /api/tasks`. `None` is an empty list.
    #[must_use]
    pub fn with_tasks_answer(self, status: u16, body: impl Into<Vec<u8>>) -> Self {
        *locked(&self.shared.tasks_answer) = Some((status, body.into()));
        self
    }

    #[must_use]
    pub fn with_close(self, close: Close) -> Self {
        *locked(&self.shared.close) = close;
        self
    }

    #[must_use]
    pub fn that_stays_on_close(self) -> Self {
        self.shared.exits_on_close.store(false, Ordering::SeqCst);
        self
    }

    /// `old.tasks_answer = ...` after the stand-in runs. `None` goes back to an empty list.
    pub fn set_tasks_answer(&self, answer: Option<(u16, Vec<u8>)>) {
        *locked(&self.shared.tasks_answer) = answer;
    }

    /// `old.health_answers = [...]`: one answer for each of the next health requests.
    pub fn set_health_answers(&self, answers: Vec<(u16, Option<Value>)>) {
        *locked(&self.shared.health_answers) = answers.into();
    }

    /// `old.stops_after_health_requests = n`.
    pub fn stop_after_health_requests(&self, count: usize) {
        *locked(&self.shared.stops_after_health_requests) = Some(count);
    }

    /// `old.requests`.
    pub fn requests(&self) -> Vec<(String, String)> {
        locked(&self.shared.requests).clone()
    }

    pub fn count(&self, method: &str, path: &str) -> usize {
        self.requests()
            .iter()
            .filter(|(m, p)| m == method && p == path)
            .count()
    }

    /// `old.closes_asked()`.
    pub fn closes_asked(&self) -> usize {
        self.count("POST", "/api/close")
    }

    /// How many lease calls reached it (`POST /api/lease` and `POST /api/lease/release`).
    pub fn lease_calls(&self) -> usize {
        locked(&self.shared.lease_requests).len()
    }

    /// `old.listening`: has nobody stopped it yet?
    pub fn listening(&self) -> bool {
        !self.shared.stopping.load(Ordering::SeqCst)
    }

    /// `old.stop()`: close the port.
    pub fn stop(&self) {
        self.shared.stop();
    }
}

impl Drop for OldWebUi {
    fn drop(&mut self) {
        self.shared.stop();
    }
}

fn accept_loop(listener: TcpListener, shared: &Arc<Shared>) {
    while !shared.stopping.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, _)) => {
                let shared = Arc::clone(shared);
                std::thread::spawn(move || handle(stream, &shared));
            }
            Err(error) if error.kind() == ErrorKind::WouldBlock => {
                std::thread::sleep(ACCEPT_POLL);
            }
            Err(_) => break,
        }
    }
    // The caller of `stop` waits for the flag below. The port must be closed before it is set.
    drop(listener);
    let (flag, signal) = &shared.closed;
    *locked(flag) = true;
    signal.notify_all();
}

/// One request: its method, its path and its body.
struct Request {
    method: String,
    path: String,
}

/// Read the head of a request and drain its body. `None` for a connection that sent nothing,
/// such as the port check of the manager.
fn read_request(stream: &mut TcpStream) -> Option<Request> {
    let mut bytes = Vec::new();
    let mut chunk = [0_u8; 2048];
    let head_end = loop {
        if let Some(at) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
            break at + 4;
        }
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return None,
            Ok(n) => bytes.extend_from_slice(&chunk[..n]),
        }
        if bytes.len() > 64 * 1024 {
            return None;
        }
    };
    let head = String::from_utf8_lossy(&bytes[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let method = first.next()?.to_owned();
    let path = first.next()?.to_owned();
    let length = lines
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, value)| value.trim().parse::<usize>().ok())
        .unwrap_or(0);
    let mut have = bytes.len() - head_end;
    while have < length {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => have += n,
        }
    }
    Some(Request { method, path })
}

fn reply(stream: &mut TcpStream, status: u16, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    // A caller that gave up has closed the connection, and that is not an error here.
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
    let _ = stream.shutdown(Shutdown::Both);
}

fn handle(mut stream: TcpStream, shared: &Arc<Shared>) {
    // The accepted socket may inherit the mode of the listening one.
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let Some(request) = read_request(&mut stream) else {
        return;
    };
    let method = request.method.as_str();
    let path = request.path.as_str();
    if method == "POST" && (path == "/api/lease" || path == "/api/lease/release") {
        locked(&shared.lease_requests).push(format!("{method} {path}"));
        // An older release has no lease routes.
        reply(&mut stream, 404, b"");
        return;
    }
    locked(&shared.requests).push((method.to_owned(), path.to_owned()));
    match (method, path) {
        ("GET", "/api/health") => health(&mut stream, shared),
        ("GET", "/api/tasks") => {
            let (status, body) = locked(&shared.tasks_answer)
                .clone()
                .unwrap_or_else(|| (200, task_list(0, &[])));
            reply(&mut stream, status, &body);
        }
        ("POST", "/api/close") => close(stream, shared),
        _ => reply(&mut stream, 404, b""),
    }
}

fn health(stream: &mut TcpStream, shared: &Arc<Shared>) {
    let (status, version) = locked(&shared.health_answers)
        .pop_front()
        .unwrap_or_else(|| (200, locked(&shared.version).clone()));
    let mut body = json!({"status": if status == 200 { "ok" } else { "busy" }});
    if let Some(version) = version {
        body["version"] = version;
    }
    let seen = shared
        .requests
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .filter(|(method, path)| method == "GET" && path == "/api/health")
        .count();
    if *locked(&shared.stops_after_health_requests) == Some(seen) {
        // Stop listening before this answer goes out, so the next connection is refused for sure
        // and not just probably.
        shared.stop();
    }
    reply(stream, status, body.to_string().as_bytes());
}

fn close(mut stream: TcpStream, shared: &Arc<Shared>) {
    let mode = *locked(&shared.close);
    match mode {
        Close::Cut => {
            let _ = stream.shutdown(Shutdown::Both);
        }
        Close::Slow(wait) => {
            std::thread::sleep(wait);
            reply(&mut stream, 200, br#"{"status": "success"}"#);
        }
        Close::Answer(status) => {
            reply(&mut stream, status, br#"{"status": "success"}"#);
            if status == 200 && shared.exits_on_close.load(Ordering::SeqCst) {
                let later = Arc::clone(shared);
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(150));
                    later.stop();
                });
            }
        }
    }
}
