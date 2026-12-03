//! Mirror of `tests/test_loopback_requests_ignore_env_proxies_r782.py`: a call to a Web UI on this
//! computer ignores the proxy variables of the environment.
//!
//! Python sets the variables with `monkeypatch.setenv` and reads `trust_env` of the client. A
//! Rust test cannot call `set_var` (it is unsafe in edition 2024, and other tests run in the same
//! process), and a Rust client has no such attribute. So the work runs in a child process, which
//! is this same test binary started with the variables set. The parent owns the stand-in proxy
//! and the stand-in Web UI, so it can read what each of them saw after the child has ended. The
//! promise is what the wire shows: with the variables set, every request reaches the Web UI and
//! the proxy sees nothing of it.
//!
//! The child starts with a control, a default client of the HTTP library. It goes to the proxy
//! and gets its `502`, which shows that the variables take effect in the child.
//!
//! Python cases and their Rust forms:
//!
//! - `TestTheDiagnosticRequests`, two cases (`sse-stats`, `recent-logs`): the child reads the
//!   info resource, which asks the Web UI for both.
//! - `TestThePooledClients`, two cases (the sync and the async client): Rust has one client for
//!   the tool, the service manager and the lease keeper. The child builds it with each of its two
//!   constructors.
//! - `TestEveryHttpxCallDeclaresItsTrust`, two cases: a scan of the Python source and a test of
//!   that scan. The wire test shows what the scan protects. Nothing is left to scan in Rust,
//!   because one builder makes every client of a local Web UI.

mod gap_mcp_support;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ai_intervention_agent::mcp::logring::LogRing;
use ai_intervention_agent::mcp::server_info::{ErrorStats, InfoSource};
use ai_intervention_agent::mcp::web_client::WebClient;
use ai_intervention_agent::mcp::webui::target_from;
use gap_mcp_support::{FakeUi, Reply, build, fast};
use serde_json::{Value, json};

const PROXY_VARIABLES: [&str; 6] = [
    "HTTP_PROXY",
    "http_proxy",
    "HTTPS_PROXY",
    "https_proxy",
    "ALL_PROXY",
    "all_proxy",
];
/// The ones that decide for an `http://` address, which is what a loopback stand-in is.
const HTTP_ADDRESS_VARIABLES: [&str; 4] = ["HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"];

const CHILD_TEST: &str = "r782_child_asks_the_web_ui_with_the_proxy_environment_set";
/// The port of the Web UI, which tells the child test that it is a child.
const PORT_VARIABLE: &str = "AIIA_R782_PORT";
const MARKER: &str = "r782 child finished its requests";

/// An HTTP proxy on a loopback port that writes down the request line of everything it is sent
/// and answers `502`.
struct FakeProxy {
    port: u16,
    request_lines: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
}

impl FakeProxy {
    fn start() -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("a port");
        let port = listener.local_addr().expect("an address").port();
        let lines: Arc<Mutex<Vec<String>>> = Arc::default();
        let stop = Arc::new(AtomicBool::new(false));
        let (keep, halt) = (Arc::clone(&lines), Arc::clone(&stop));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if halt.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(stream) = stream else { continue };
                let keep = Arc::clone(&keep);
                std::thread::spawn(move || answer(stream, &keep));
            }
        });
        Self {
            port,
            request_lines: lines,
            stop,
        }
    }

    fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    fn lines(&self) -> Vec<String> {
        self.request_lines
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Drop for FakeProxy {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        drop(TcpStream::connect(("127.0.0.1", self.port)));
    }
}

fn answer(mut stream: TcpStream, lines: &Mutex<Vec<String>>) {
    drop(stream.set_read_timeout(Some(Duration::from_secs(10))));
    let mut head = Vec::new();
    let mut chunk = [0u8; 2048];
    while !head.windows(4).any(|window| window == b"\r\n\r\n") {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(count) => head.extend_from_slice(&chunk[..count]),
        }
    }
    let first = String::from_utf8_lossy(&head)
        .lines()
        .next()
        .unwrap_or_default()
        .to_owned();
    lines
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(first);
    drop(
        stream.write_all(
            b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        ),
    );
}

/// The work of the child. It does nothing in a normal run. The parent starts this binary again
/// with the proxy variables set and the port of the Web UI, and this is the test that it asks for.
#[tokio::test]
async fn r782_child_asks_the_web_ui_with_the_proxy_environment_set() {
    let Ok(port) = std::env::var(PORT_VARIABLE) else {
        return;
    };
    let port: u16 = port.parse().expect("a port");

    // The control: a client that trusts the environment goes to the proxy, which says 502.
    let control = reqwest::Client::new()
        .get(format!("http://127.0.0.1:{port}/api/health"))
        .send()
        .await
        .expect("the control reaches the proxy");
    assert_eq!(control.status().as_u16(), 502, "the answer of the proxy");

    let built = build(port, fast(), |_| {});
    let target = target_from(built.config.as_ref(), &|_: &str| None).expect("a target");

    // `TestThePooledClients`: the client that the tool and the service use, in both of its forms.
    for client in [
        WebClient::new().expect("a client"),
        WebClient::with_connect_timeout(Duration::from_secs(1)).expect("a client"),
    ] {
        let reply = client
            .get(&target, "/api/health", None)
            .await
            .expect("the Web UI answers");
        assert_eq!(reply.status, 200, "the answer of the Web UI, not the proxy");
    }

    // `TestTheDiagnosticRequests`: the info resource asks for the sse stats and the recent logs.
    let source = InfoSource::new(
        Arc::clone(&built.config),
        Arc::new(|_: &str| None),
        WebClient::new().expect("a client"),
        Arc::clone(&built.service),
        LogRing::new(),
        ErrorStats::new(),
    );
    let info = source.read().await;
    assert_eq!(
        info["sse_bus"]["emit_total"],
        Value::from(7),
        "the stats came from the Web UI: {info}"
    );
    assert_eq!(
        info["recent_logs"]["web_ui_count"],
        Value::from(0),
        "the logs came from the Web UI: {info}"
    );
    println!("{MARKER}");
}

/// Start the child with these variables set to the proxy and no `NO_PROXY`.
async fn run_child(variables: &[&str], proxy: &FakeProxy, ui: &FakeUi) {
    let mut command = tokio::process::Command::new(std::env::current_exe().expect("a path"));
    command
        .args(["--exact", CHILD_TEST, "--nocapture", "--test-threads=1"])
        .env(PORT_VARIABLE, ui.port.to_string())
        .env_remove("NO_PROXY")
        .env_remove("no_proxy");
    for name in PROXY_VARIABLES {
        command.env_remove(name);
    }
    for name in variables {
        command.env(name, proxy.url());
    }
    let output = command.output().await.expect("the child starts");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        stdout.contains(MARKER),
        "the child did not run its test: {stdout}"
    );
}

async fn web_ui() -> FakeUi {
    let ui = FakeUi::start().await;
    ui.answer(
        "GET",
        "/api/system/sse-stats",
        Reply::Json(200, json!({"success": true, "emit_total": 7})),
    );
    ui.answer(
        "GET",
        "/api/system/recent-logs",
        Reply::Json(200, json!({"success": true, "entries": []})),
    );
    ui
}

/// What the proxy was asked for, besides the control request of the child.
fn asked_the_proxy(proxy: &FakeProxy, ui: &FakeUi) -> Vec<String> {
    let control = format!("GET http://127.0.0.1:{}/api/health HTTP/1.1", ui.port);
    proxy
        .lines()
        .into_iter()
        .filter(|line| *line != control)
        .collect()
}

#[tokio::test]
async fn every_variable_alone_leaves_the_requests_to_the_web_ui() {
    for variable in HTTP_ADDRESS_VARIABLES {
        let (proxy, ui) = (FakeProxy::start(), web_ui().await);
        run_child(&[variable], &proxy, &ui).await;
        assert_eq!(
            asked_the_proxy(&proxy, &ui),
            Vec::<String>::new(),
            "{variable}: the proxy was asked for a request of the Web UI"
        );
        // The control went to the proxy, and nothing else did.
        assert_eq!(proxy.lines().len(), 1, "{variable}: {:?}", proxy.lines());
        assert!(
            ui.hits("GET", "/api/health") >= 2,
            "{variable}: the Web UI saw the health checks of the two clients"
        );
        assert_eq!(ui.hits("GET", "/api/system/sse-stats"), 1, "{variable}");
        assert!(ui.hits("GET", "/api/system/recent-logs") >= 1, "{variable}");
    }
}

#[tokio::test]
async fn all_variables_together_leave_the_requests_to_the_web_ui() {
    let (proxy, ui) = (FakeProxy::start(), web_ui().await);
    run_child(&HTTP_ADDRESS_VARIABLES, &proxy, &ui).await;
    assert_eq!(asked_the_proxy(&proxy, &ui), Vec::<String>::new());
    assert_eq!(proxy.lines().len(), 1, "{:?}", proxy.lines());
    assert!(ui.hits("GET", "/api/health") >= 2);
    assert_eq!(ui.hits("GET", "/api/system/sse-stats"), 1);
}
