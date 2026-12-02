//! A stand-in for a Bark server, for tests that must not reach the internet.
//!
//! It listens on a loopback port, writes down every request it gets and answers as its script
//! says. A script is a list of replies. The first request gets the first reply, and so on. When
//! the list has run out the server answers as a healthy Bark server does.
//!
//! The server speaks just enough HTTP/1.1 for a push: one request per connection, a body with a
//! `Content-Length`, an answer with `Connection: close`.

use std::collections::{BTreeMap, VecDeque};
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// The request headers that a log keeps, in this order. They are the ones that say how a client
/// writes a push. The others (`Accept`, `Connection`) differ between clients without meaning.
const LOGGED_HEADERS: [&str; 5] = [
    "host",
    "content-type",
    "user-agent",
    "content-length",
    "authorization",
];

/// How long a connection may stay silent before the server drops it.
const READ_LIMIT: Duration = Duration::from_secs(10);

const MAX_HEAD_BYTES: usize = 64 * 1024;

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One scripted answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reply {
    #[serde(default = "ok")]
    pub status: u16,
    /// The `Content-Type` of the answer. No header is sent when this is absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    #[serde(default)]
    pub body: String,
    /// How long the server waits after reading the request, before it answers.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub delay_ms: u64,
    /// Close the connection without any answer.
    #[serde(default, skip_serializing_if = "is_false")]
    pub abort: bool,
}

fn ok() -> u16 {
    200
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

fn is_false(value: &bool) -> bool {
    !*value
}

impl Reply {
    /// What a healthy Bark server says to a push.
    pub fn success() -> Self {
        Self {
            status: 200,
            content_type: Some("application/json".to_owned()),
            body: "{\"code\":200,\"message\":\"success\"}".to_owned(),
            delay_ms: 0,
            abort: false,
        }
    }
}

/// One request as the server saw it.
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    pub method: String,
    /// The request target, as the client wrote it.
    pub path: String,
    /// The logged headers that the request had, in the order of the list above. Names are in
    /// lower case.
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Seen {
    /// The log entry as JSON: `method`, `path`, `headers` and `body`.
    pub fn to_value(&self) -> Value {
        let headers: Map<String, Value> = self
            .headers
            .iter()
            .map(|(name, value)| (name.clone(), Value::from(value.as_str())))
            .collect();
        json!({
            "method": self.method,
            "path": self.path,
            "headers": headers,
            "body": self.body,
        })
    }
}

struct Shared {
    replies: Mutex<VecDeque<Reply>>,
    seen: Mutex<Vec<Seen>>,
    arrived: Condvar,
}

/// A running fake Bark server. Dropping it stops the listener.
pub struct FakeBark {
    port: u16,
    shared: Arc<Shared>,
    stop: Arc<AtomicBool>,
}

impl FakeBark {
    /// Start listening on a free loopback port.
    ///
    /// # Errors
    /// When no port can be bound or the listener thread cannot start.
    pub fn start(replies: Vec<Reply>) -> io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let port = listener.local_addr()?.port();
        let shared = Arc::new(Shared {
            replies: Mutex::new(replies.into()),
            seen: Mutex::new(Vec::new()),
            arrived: Condvar::new(),
        });
        let stop = Arc::new(AtomicBool::new(false));
        let (for_listener, stopped) = (Arc::clone(&shared), Arc::clone(&stop));
        std::thread::Builder::new()
            .name("fake-bark".to_owned())
            .spawn(move || {
                for stream in listener.incoming() {
                    if stopped.load(Ordering::SeqCst) {
                        break;
                    }
                    let Ok(stream) = stream else { continue };
                    let shared = Arc::clone(&for_listener);
                    std::thread::spawn(move || serve(&shared, stream));
                }
            })?;
        Ok(Self { port, shared, stop })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// The address to put into a `bark_url`, without a path: `http://127.0.0.1:PORT`.
    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// The value of a `Host` header that names this server.
    pub fn host_port(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }

    /// Every request so far, in the order of arrival.
    pub fn seen(&self) -> Vec<Seen> {
        locked(&self.shared.seen).clone()
    }

    /// Wait until `count` requests have arrived or `limit` has passed, then return every request
    /// so far. A push that the code under test sends from a background task arrives after the
    /// answer to the caller of the route, so a test waits here before it reads the log.
    pub fn wait_for(&self, count: usize, limit: Duration) -> Vec<Seen> {
        let deadline = Instant::now() + limit;
        let mut seen = locked(&self.shared.seen);
        while seen.len() < count {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            seen = self
                .shared
                .arrived
                .wait_timeout(seen, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        seen.clone()
    }
}

impl Drop for FakeBark {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // The listener thread sits in `accept`. A connection wakes it so that it sees the flag.
        drop(TcpStream::connect(("127.0.0.1", self.port)));
    }
}

/// An address on this machine where nothing listens, for a refused connection.
///
/// # Errors
/// When no port can be bound.
pub fn closed_port_url() -> io::Result<String> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let port = listener.local_addr()?.port();
    drop(listener);
    Ok(format!("http://127.0.0.1:{port}"))
}

/// A fake Bark server and the names that a scenario uses to reach it.
///
/// The names hold whole addresses, never a bare port. The normalizer swaps each value for its
/// name in a transcript, and a bare port could match inside a longer number.
pub struct Rig {
    server: FakeBark,
    vars: BTreeMap<String, String>,
}

impl Rig {
    /// Start the server with the replies of a scenario.
    ///
    /// # Errors
    /// When no port can be bound or the listener thread cannot start.
    pub fn start(replies: Vec<Reply>) -> io::Result<Self> {
        let server = FakeBark::start(replies)?;
        let dead = closed_port_url()?;
        let dead_host = dead.trim_start_matches("http://").to_owned();
        let vars = BTreeMap::from([
            ("bark_url".to_owned(), format!("{}/push", server.base_url())),
            ("bark_host".to_owned(), server.host_port()),
            ("bark_dead_url".to_owned(), format!("{dead}/push")),
            ("bark_dead_host".to_owned(), dead_host),
        ]);
        Ok(Self { server, vars })
    }

    pub fn server(&self) -> &FakeBark {
        &self.server
    }

    /// The names of a scenario and their values.
    pub fn vars(&self) -> &BTreeMap<String, String> {
        &self.vars
    }
}

fn serve(shared: &Shared, mut stream: TcpStream) {
    if stream.set_read_timeout(Some(READ_LIMIT)).is_err() {
        return;
    }
    let Some(request) = read_request(&mut stream) else {
        return;
    };
    let reply = {
        let mut replies = locked(&shared.replies);
        let reply = replies.pop_front().unwrap_or_else(Reply::success);
        locked(&shared.seen).push(request);
        shared.arrived.notify_all();
        reply
    };
    if reply.delay_ms > 0 {
        std::thread::sleep(Duration::from_millis(reply.delay_ms));
    }
    if reply.abort {
        drop(stream.shutdown(Shutdown::Both));
        return;
    }
    // A client that gave up while it waited has closed the socket. There is nobody to tell.
    drop(write_reply(&mut stream, &reply));
}

fn read_request(stream: &mut TcpStream) -> Option<Seen> {
    let mut buffer = Vec::new();
    let mut chunk = [0_u8; 8192];
    let head_end = loop {
        if let Some(found) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            break found;
        }
        if buffer.len() > MAX_HEAD_BYTES {
            return None;
        }
        let read = stream.read(&mut chunk).ok()?;
        if read == 0 {
            return None;
        }
        buffer.extend_from_slice(&chunk[..read]);
    };
    let head = String::from_utf8_lossy(&buffer[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut request_line = lines.next()?.splitn(3, ' ');
    let method = request_line.next()?.to_owned();
    let path = request_line.next()?.to_owned();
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
        let read = stream.read(&mut chunk).ok()?;
        if read == 0 {
            return None;
        }
        body.extend_from_slice(&chunk[..read]);
    }
    body.truncate(length);

    let kept = LOGGED_HEADERS
        .iter()
        .filter_map(|wanted| {
            headers
                .iter()
                .find(|(name, _)| name == wanted)
                .map(|(name, value)| (name.clone(), value.clone()))
        })
        .collect();
    Some(Seen {
        method,
        path,
        headers: kept,
        body: String::from_utf8_lossy(&body).into_owned(),
    })
}

fn write_reply(stream: &mut TcpStream, reply: &Reply) -> io::Result<()> {
    let mut head = format!("HTTP/1.1 {} Reply\r\n", reply.status);
    if let Some(content_type) = &reply.content_type {
        head.push_str(&format!("Content-Type: {content_type}\r\n"));
    }
    head.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        reply.body.len()
    ));
    stream.write_all(head.as_bytes())?;
    stream.write_all(reply.body.as_bytes())?;
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Send one request and read the whole answer.
    fn exchange(port: u16, request: &str) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("read timeout");
        stream.write_all(request.as_bytes()).expect("write");
        let mut answer = String::new();
        drop(stream.read_to_string(&mut answer));
        answer
    }

    fn push(body: &str) -> String {
        format!(
            "POST /push?x=1 HTTP/1.1\r\nHost: 127.0.0.1:1\r\nContent-Type: application/json\r\n\
             User-Agent: test\r\nAccept: */*\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
    }

    fn reply(status: u16, body: &str) -> Reply {
        Reply {
            status,
            content_type: Some("text/plain".to_owned()),
            body: body.to_owned(),
            delay_ms: 0,
            abort: false,
        }
    }

    #[test]
    fn a_request_is_logged_with_the_headers_that_matter() {
        let server = FakeBark::start(vec![]).expect("start");
        exchange(server.port(), &push("{\"a\":1}"));
        let seen = server.seen();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].method, "POST");
        assert_eq!(seen[0].path, "/push?x=1");
        assert_eq!(seen[0].body, "{\"a\":1}");
        let names: Vec<&str> = seen[0].headers.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            ["host", "content-type", "user-agent", "content-length"]
        );
    }

    #[test]
    fn the_log_as_json_keeps_the_order_of_the_keys() {
        let server = FakeBark::start(vec![]).expect("start");
        exchange(server.port(), &push("{}"));
        let text = server.seen()[0].to_value().to_string();
        assert_eq!(
            text,
            "{\"method\":\"POST\",\"path\":\"/push?x=1\",\"headers\":{\"host\":\"127.0.0.1:1\",\
             \"content-type\":\"application/json\",\"user-agent\":\"test\",\
             \"content-length\":\"2\"},\"body\":\"{}\"}"
        );
    }

    #[test]
    fn the_replies_come_in_script_order_and_then_a_success() {
        let server = FakeBark::start(vec![reply(404, "no"), reply(500, "boom")]).expect("start");
        let first = exchange(server.port(), &push("1"));
        let second = exchange(server.port(), &push("2"));
        let third = exchange(server.port(), &push("3"));
        assert!(first.starts_with("HTTP/1.1 404 "), "{first}");
        assert!(first.contains("Content-Type: text/plain"), "{first}");
        assert!(first.ends_with("\r\n\r\nno"), "{first}");
        assert!(second.starts_with("HTTP/1.1 500 "), "{second}");
        assert!(third.starts_with("HTTP/1.1 200 "), "{third}");
        assert!(
            third.ends_with("{\"code\":200,\"message\":\"success\"}"),
            "{third}"
        );
    }

    #[test]
    fn a_reply_without_a_content_type_sends_no_such_header() {
        let mut bare = reply(200, "x");
        bare.content_type = None;
        let server = FakeBark::start(vec![bare]).expect("start");
        let answer = exchange(server.port(), &push("1"));
        assert!(
            !answer.to_ascii_lowercase().contains("content-type"),
            "{answer}"
        );
    }

    #[test]
    fn an_aborted_reply_closes_the_connection_with_no_bytes() {
        let mut dead = reply(200, "");
        dead.abort = true;
        let server = FakeBark::start(vec![dead]).expect("start");
        assert_eq!(exchange(server.port(), &push("1")), "");
        assert_eq!(server.seen().len(), 1, "the request is logged all the same");
    }

    #[test]
    fn a_delayed_reply_waits_after_the_request_is_logged() {
        let mut slow = reply(200, "late");
        slow.delay_ms = 300;
        let server = FakeBark::start(vec![slow]).expect("start");
        let started = Instant::now();
        let answer = exchange(server.port(), &push("1"));
        assert!(started.elapsed() >= Duration::from_millis(300));
        assert!(answer.ends_with("late"), "{answer}");
    }

    #[test]
    fn wait_for_returns_when_the_count_is_reached() {
        let server = FakeBark::start(vec![]).expect("start");
        let port = server.port();
        let sender = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            exchange(port, &push("1"));
        });
        let seen = server.wait_for(1, Duration::from_secs(5));
        assert_eq!(seen.len(), 1);
        sender.join().expect("sender");
    }

    #[test]
    fn wait_for_gives_up_at_the_limit_and_returns_what_there_is() {
        let server = FakeBark::start(vec![]).expect("start");
        let started = Instant::now();
        let seen = server.wait_for(1, Duration::from_millis(150));
        assert!(seen.is_empty());
        assert!(started.elapsed() >= Duration::from_millis(150));
    }

    #[test]
    fn a_closed_port_refuses_a_connection() {
        let url = closed_port_url().expect("a port");
        let port: u16 = url
            .rsplit(':')
            .next()
            .expect("port")
            .parse()
            .expect("number");
        assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
    }

    #[test]
    fn a_rig_names_the_server_and_a_port_where_nothing_listens() {
        let rig = Rig::start(vec![]).expect("start");
        let vars = rig.vars();
        assert_eq!(
            vars["bark_url"],
            format!("http://{}/push", rig.server().host_port())
        );
        assert_eq!(vars["bark_host"], rig.server().host_port());
        assert_ne!(vars["bark_dead_host"], vars["bark_host"]);
        assert_eq!(
            vars["bark_dead_url"],
            format!("http://{}/push", vars["bark_dead_host"])
        );
        let dead_port: u16 = vars["bark_dead_host"]
            .rsplit(':')
            .next()
            .expect("port")
            .parse()
            .expect("number");
        assert!(TcpStream::connect(("127.0.0.1", dead_port)).is_err());
        exchange(rig.server().port(), &push("1"));
        assert_eq!(rig.server().seen().len(), 1);
    }

    #[test]
    fn a_reply_reads_from_json_with_defaults() {
        let reply: Reply = serde_json::from_str("{\"body\":\"x\"}").expect("parse");
        assert_eq!(reply.status, 200);
        assert_eq!(reply.body, "x");
        assert_eq!(reply.delay_ms, 0);
        assert!(!reply.abort);
        assert!(serde_json::from_str::<Reply>("{\"stauts\":500}").is_err());
    }
}
