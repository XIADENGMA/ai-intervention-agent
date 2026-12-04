//! Locks for the API token that the MCP process shows to the Web UI.
//!
//! `tests/test_mcp_side_shows_the_token.py`, 53 cases. Python adds the token in an `httpx` event
//! hook, one hook for each client it builds, and a scan of the source checks that no call forgets
//! it. Rust has no hooks and no scan. The rule is `token_for_host`, and a request carries the
//! header when the `Target` that it goes to has a token. Each call, each poll and each lease
//! request makes its target from the configuration of now, so a token that was rotated reaches
//! the next request. The tests therefore read the header on the wire, at a stand-in Web UI that
//! has a token wall, and they ask a real Web UI at the end.
//!
//! The stand-in listens on `127.0.0.1`. A host written `127.1` is no loopback address by its
//! text, so the rule shows the token to it, and the address resolves to `127.0.0.1`. That puts
//! the header on the wire without a LAN address.
//!
//! Python cases and their Rust forms:
//!
//! - `TestTheHook`, 13 URL cases, and `TestTheHeaderOfAPlainCall`, 12 host cases, one rule:
//!   `a_web_ui_that_is_not_on_this_computer_gets_the_token`,
//!   `a_web_ui_on_this_computer_never_gets_it`, `without_a_token_nothing_is_sent`. The hosts of
//!   both lists are in the tables, in the form of a URL and in the form of a plain call.
//!   The vector `mcp_urls` replays the rule on 400 more hosts.
//! - `test_a_request_keeps_the_headers_it_had`: `the_token_goes_beside_the_content_type`.
//! - `test_a_token_that_was_rotated_is_used_by_the_next_request`, `..._follows_a_token_that_was_
//!   rotated`: the `rotated` tests.
//! - `test_the_async_hook_does_the_same`: one client in Rust, so one path.
//! - `TestTheClientsOfTheMcpServer`: the lease keeper, the close at exit, and the tool call.
//!   The sync client, the async client and the session helper are one `WebClient`.
//! - `TestAnMcpClientAndARealWebUI`: the `a_real_web_ui_...` tests, which start the binary on a
//!   LAN address of this machine. They say so and end early when there is none.
//! - `TestTheDiagnosticFetchesOfTheMcpServer`: the `diagnostic` tests.
//! - `TestEveryCallToTheWebUiShowsTheToken`: no Rust form. It reads the source of Python for
//!   `httpx` calls. Every request here goes through `WebClient::prepare`, and the wire tests
//!   show that each kind of request has the header.
//! - `test_a_configuration_that_cannot_be_read_does_not_break_the_request`: no Rust form. A
//!   configuration is a value that was read before, so it cannot fail at the moment of a request.

mod gap_mcp_support;
mod ports;

use std::fs;
use std::net::{IpAddr, UdpSocket};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::mcp::logring::LogRing;
use ai_intervention_agent::mcp::server_info::{ErrorStats, InfoSource};
use ai_intervention_agent::mcp::web_client::{TOKEN_HEADER, Target, WebClient, token_for_host};
use ai_intervention_agent::mcp::webui::{WebUiProvider, target_from};
use ai_intervention_agent::service::keeper::{LeaseKeeper, TokenSource};
use gap_mcp_support::{FakeUi, Reply, Rig, build, fast};
use serde_json::{Value, json};

const TOKEN: &str = "mcp-token-0123456789-abcdefghi";
const NEW_TOKEN: &str = "new-token-0123456789-abcdefghi";
const LAN: &str = "192.168.10.6";
/// Not a loopback address by its text, and the address of this computer by its meaning.
const REMOTE: &str = "127.1";
const STATS: &str = "/api/system/sse-stats";
const LOGS: &str = "/api/system/recent-logs";

/// The configuration of a client that goes to `host` and has `token`.
fn configured(host: &str, token: &str) -> impl FnOnce(&mut Config) {
    let (host, token) = (host.to_owned(), token.to_owned());
    move |config| {
        config.network_security.bind_interface = host;
        config.network_security.api_token = token;
    }
}

/// Another token in the configuration of a rig, as a rotation writes it.
fn rotate(config: &ConfigHandle, token: &str) {
    let mut next = (*config.snapshot()).clone();
    next.network_security.api_token = token.to_owned();
    config.replace(next);
}

/// A tool service that goes to `REMOTE` with `token`, and a stand-in Web UI that asks for `wall`.
async fn walled(token: &str, wall: &str) -> Rig {
    let rig = Rig::with(fast(), configured(REMOTE, token)).await;
    rig.ui.wall(wall);
    rig
}

fn answer() -> Value {
    json!({"user_input": "done", "selected_options": []})
}

/// The tokens of every request that came, except the health check, which needs none.
fn tokens_of_all(ui: &FakeUi) -> Vec<(String, Option<String>)> {
    ui.all_hits()
        .into_iter()
        .filter(|hit| hit.path != "/api/health")
        .map(|hit| (format!("{} {}", hit.method, hit.path), hit.token))
        .collect()
}

// ---------------------------------------------------------------------------------------------
// The rule
// ---------------------------------------------------------------------------------------------

/// `TestTheHook.test_a_web_ui_that_is_not_on_this_computer_gets_the_token` and
/// `TestTheHeaderOfAPlainCall.test_a_web_ui_that_is_not_on_this_computer_gets_the_token`. The
/// hook reads the host of a URL, which has no brackets, and a plain call has them.
#[test]
fn a_web_ui_that_is_not_on_this_computer_gets_the_token() {
    for host in [
        LAN,
        "10.0.0.5",
        "ai.local",
        "example.com",
        "fe80::1",
        "[fe80::1]",
    ] {
        assert_eq!(
            token_for_host(host, TOKEN).as_deref(),
            Some(TOKEN),
            "{host}"
        );
    }
}

/// `TestTheHook.test_a_web_ui_on_this_computer_never_gets_it` and
/// `TestTheHeaderOfAPlainCall.test_a_web_ui_on_this_computer_never_gets_it`.
#[test]
fn a_web_ui_on_this_computer_never_gets_it() {
    for host in [
        "127.0.0.1",
        "127.0.0.2",
        "localhost",
        "LOCALHOST",
        "[::1]",
        "::1",
        "0.0.0.0",
        "[::]",
        "::",
        "",
    ] {
        assert_eq!(token_for_host(host, TOKEN), None, "{host:?}");
    }
}

/// `test_without_a_token_the_request_is_left_alone` and `test_without_a_token_nothing_is_sent`.
#[test]
fn without_a_token_nothing_is_sent() {
    assert_eq!(token_for_host(LAN, ""), None);
    let built = build(8080, fast(), configured(LAN, ""));
    let target = built.provider.target().expect("a target");
    assert_eq!(target.token, None);
}

/// The header that the client sends is the one that the Web UI reads.
#[test]
fn the_header_is_x_api_token_and_the_web_ui_reads_it() {
    assert_eq!(TOKEN_HEADER, "X-API-Token");
    assert_eq!(TOKEN_HEADER, ai_intervention_agent::web::auth::TOKEN_HEADER);
}

/// `TestTheDiagnosticFetches.test_both_fetches_send_the_token_only_beyond_this_computer`, at the
/// level of the target: a loopback host, `localhost` and a wildcard address show nothing, and a
/// LAN address shows the token.
#[test]
fn the_target_of_the_configuration_shows_the_token_only_beyond_this_computer() {
    for (host, shown) in [
        ("127.0.0.1", false),
        ("localhost", false),
        ("0.0.0.0", false),
        (LAN, true),
    ] {
        let built = build(8080, fast(), configured(host, TOKEN));
        let target = built.provider.target().expect("a target");
        assert_eq!(target.token.as_deref(), shown.then_some(TOKEN), "{host}");
    }
}

/// `test_a_token_that_was_rotated_is_used_by_the_next_request`: the target is made from the
/// configuration of now.
#[test]
fn a_target_follows_a_token_that_was_rotated() {
    let built = build(8080, fast(), configured(LAN, TOKEN));
    let first = built.provider.target().expect("a target");
    assert_eq!(first.token.as_deref(), Some(TOKEN));
    rotate(&built.config, NEW_TOKEN);
    let next = built.provider.target().expect("a target");
    assert_eq!(next.token.as_deref(), Some(NEW_TOKEN));
}

// ---------------------------------------------------------------------------------------------
// The tool call on the wire
// ---------------------------------------------------------------------------------------------

/// `TestAnMcpClientAndARealWebUI.test_the_client_with_the_hook_is_let_in`,
/// `test_the_client_makes_a_task_and_reads_it_back` and `TestTheClientsOfTheMcpServer`, the
/// sync and the async client: every request of a call that the wall let in has the token.
#[tokio::test]
async fn every_request_of_a_tool_call_carries_the_token() {
    let rig = walled(TOKEN, TOKEN).await;
    let blocks = rig.answered(answer()).await;
    assert!(!blocks.is_empty(), "the answer came through the wall");
    assert_eq!(rig.ui.posted().len(), 1, "the wall let the task in");
    let all = tokens_of_all(&rig.ui);
    for path in ["POST /api/tasks", "GET /api/tasks/", "GET /api/events"] {
        assert!(
            all.iter().any(|(name, _)| name.starts_with(path)),
            "a request {path}: {all:?}"
        );
    }
    for (name, token) in &all {
        assert_eq!(token.as_deref(), Some(TOKEN), "{name}");
    }
}

/// `test_a_request_keeps_the_headers_it_had`: the token goes beside the content type.
#[tokio::test]
async fn the_token_goes_beside_the_content_type() {
    let rig = walled(TOKEN, TOKEN).await;
    rig.answered(answer()).await;
    let post = rig
        .ui
        .all_hits()
        .into_iter()
        .find(|hit| hit.method == "POST" && hit.path == "/api/tasks")
        .expect("a post");
    assert_eq!(post.content_type.as_deref(), Some("application/json"));
    assert_eq!(post.token.as_deref(), Some(TOKEN));
}

/// `TestAnMcpClientAndARealWebUI.test_the_client_without_the_hook_is_refused`: a client that has
/// no token meets `401` with `token_required`, and nothing is posted.
#[tokio::test]
async fn a_client_without_the_token_is_refused_by_the_wall() {
    let rig = walled("", TOKEN).await;
    rig.call().await;
    assert!(rig.ui.posted().is_empty(), "nothing got through");
    let all = tokens_of_all(&rig.ui);
    assert!(!all.is_empty(), "the client tried");
    for (name, token) in &all {
        assert_eq!(token, &None, "{name}");
    }
}

/// `test_a_web_ui_on_this_computer_never_gets_it`, on the wire: a call to a Web UI on this
/// computer shows no token, though the configuration has one.
#[tokio::test]
async fn a_call_to_a_web_ui_on_this_computer_shows_no_token() {
    for host in ["127.0.0.1", "localhost", "0.0.0.0"] {
        let rig = Rig::with(fast(), configured(host, TOKEN)).await;
        let blocks = rig.answered(answer()).await;
        assert!(!blocks.is_empty(), "{host}");
        let all = tokens_of_all(&rig.ui);
        assert!(!all.is_empty(), "{host}");
        for (name, token) in &all {
            assert_eq!(token, &None, "{host}: {name}");
        }
    }
}

/// `TestAnMcpClientAndARealWebUI.test_the_client_makes_a_task_and_reads_it_back`, the close: a
/// call that is cancelled closes its task, and the close shows the token.
#[tokio::test]
async fn the_close_of_a_task_carries_the_token() {
    let rig = walled(TOKEN, TOKEN).await;
    let (cancel, call) = rig.spawn_cancellable(json!({"message": "hello"}));
    let task_id = rig.ui.task_id(0).await;
    cancel.cancel();
    rig.ui
        .until("the task was closed", |ui| ui.closed().contains(&task_id))
        .await;
    let path = format!("/api/tasks/{task_id}/close");
    assert_eq!(
        rig.ui.tokens("POST", &path),
        vec![Some(TOKEN.to_owned())],
        "the close passed the wall with the token"
    );
    drop(call);
}

/// `test_the_client_that_closes_waiting_tasks_at_exit_carries_the_hook`.
#[tokio::test]
async fn the_close_at_exit_carries_the_token() {
    let rig = walled(TOKEN, TOKEN).await;
    let (cancel, call) = rig.spawn_cancellable(json!({"message": "hello"}));
    let task_id = rig.ui.task_id(0).await;
    rig.service.shutdown().await;
    assert!(
        rig.ui.closed().contains(&task_id),
        "the wall let the close in"
    );
    let path = format!("/api/tasks/{task_id}/close");
    assert_eq!(rig.ui.tokens("POST", &path), vec![Some(TOKEN.to_owned())]);
    cancel.cancel();
    drop(call);
}

/// `test_a_token_that_was_rotated_is_used_by_the_next_request` and
/// `test_the_client_follows_a_token_that_was_rotated`: the second call of a process uses the new
/// token, and the wall now asks for it.
#[tokio::test]
async fn a_token_that_was_rotated_is_used_by_the_next_call() {
    let rig = walled(TOKEN, TOKEN).await;
    rig.answered(answer()).await;
    rotate(&rig.config, NEW_TOKEN);
    rig.ui.wall(NEW_TOKEN);
    let blocks = rig.answered(answer()).await;
    assert!(!blocks.is_empty(), "the new token passed the wall");
    let posts = rig.ui.tokens("POST", "/api/tasks");
    assert_eq!(
        posts,
        vec![Some(TOKEN.to_owned()), Some(NEW_TOKEN.to_owned())]
    );
}

/// The same, inside one wait: a token that is rotated while a call waits reaches the next poll
/// of the task. A stale token would be refused by the wall, and the answer would be lost.
#[tokio::test]
async fn a_token_that_is_rotated_during_a_wait_reaches_the_next_poll() {
    let rig = walled(TOKEN, TOKEN).await;
    let call = rig.spawn(json!({"message": "hello"}));
    let task_id = rig.ui.task_id(0).await;
    rotate(&rig.config, NEW_TOKEN);
    rig.ui.wall(NEW_TOKEN);
    rig.ui.complete(&task_id, &answer(), true);
    let blocks = call
        .await
        .expect("the call did not panic")
        .expect("the call returned content");
    assert!(!blocks.is_empty());
    let polls = rig.ui.tokens("GET", &format!("/api/tasks/{task_id}"));
    assert_eq!(
        polls.last(),
        Some(&Some(NEW_TOKEN.to_owned())),
        "the last poll: {polls:?}"
    );
}

// ---------------------------------------------------------------------------------------------
// The lease keeper
// ---------------------------------------------------------------------------------------------

/// `test_the_lease_keeper_client_carries_the_hook` and
/// `TestAnMcpClientAndARealWebUI.test_the_client_renews_its_lease_and_gives_it_back`: the keeper
/// renews and releases with the token, and a token that was rotated reaches its next request.
#[tokio::test]
async fn the_lease_keeper_shows_the_token_and_follows_a_rotation() {
    let ui = FakeUi::start().await;
    ui.wall(TOKEN);
    let built = build(ui.port, fast(), configured(REMOTE, TOKEN));
    let target = built.provider.target().expect("a target");
    let current = Arc::new(Mutex::new(TOKEN.to_owned()));
    let source: TokenSource = {
        let current = Arc::clone(&current);
        Arc::new(move || {
            current
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        })
    };
    let keeper = LeaseKeeper::with_options(
        source,
        Duration::from_millis(50),
        Some("holder-aaaa".to_owned()),
    )
    .expect("a keeper");
    keeper.keep(&target);
    ui.until("a renewal", |ui| ui.hits("POST", "/api/lease") >= 1)
        .await;
    for token in ui.tokens("POST", "/api/lease") {
        assert_eq!(token.as_deref(), Some(TOKEN));
    }

    *current.lock().unwrap_or_else(PoisonError::into_inner) = NEW_TOKEN.to_owned();
    ui.wall(NEW_TOKEN);
    let before = ui.hits("POST", "/api/lease");
    ui.until("a renewal with the new token", |ui| {
        ui.hits("POST", "/api/lease") > before + 1
    })
    .await;
    let released = keeper.release().await;
    assert!(released.is_some(), "the release passed the wall");
    let tokens = ui.tokens("POST", "/api/lease");
    assert_eq!(
        tokens.last(),
        Some(&Some(NEW_TOKEN.to_owned())),
        "the release shows the token of now"
    );
    let releases = ui.tokens("POST", "/api/lease/release");
    assert_eq!(releases, vec![Some(NEW_TOKEN.to_owned())]);
}

// ---------------------------------------------------------------------------------------------
// The diagnostic fetches
// ---------------------------------------------------------------------------------------------

/// An info source that reads from a stand-in Web UI that answers both routes.
async fn info_for(host: &str, token: &str, wall: &str) -> (FakeUi, Arc<InfoSource>) {
    let ui = FakeUi::start().await;
    ui.wall(wall);
    ui.answer(
        "GET",
        STATS,
        Reply::Json(
            200,
            json!({"success": true, "emit_total": 42, "latest_event_id": 42}),
        ),
    );
    ui.answer(
        "GET",
        LOGS,
        Reply::Json(
            200,
            json!({"success": true, "entries": [{"ts_unix": 1, "message": "a"}], "count": 1}),
        ),
    );
    let built = build(ui.port, fast(), configured(host, token));
    let source = Arc::new(InfoSource::new(
        Arc::clone(&built.config),
        Arc::new(|_: &str| None),
        WebClient::new().expect("a client"),
        Arc::clone(&built.service),
        LogRing::new(),
        ErrorStats::new(),
    ));
    (ui, source)
}

/// `test_a_web_ui_on_a_lan_address_gives_its_event_counters` and
/// `test_a_web_ui_on_a_lan_address_gives_its_latest_log_lines`: both fetches pass the wall with
/// the token.
#[tokio::test]
async fn the_diagnostic_fetches_pass_the_wall_with_the_token() {
    let (ui, source) = info_for(REMOTE, TOKEN, TOKEN).await;
    let info = source.read().await;
    let bus = &info["sse_bus"];
    assert!(bus.get("error").is_none(), "no error: {bus}");
    assert_eq!(bus["emit_total"], json!(42));
    let logs = &info["recent_logs"];
    assert!(
        logs["web_ui_meta"].get("error").is_none(),
        "no error: {logs}"
    );
    let entries = logs["entries"].as_array().expect("entries");
    assert!(
        entries.iter().any(|entry| entry["message"] == "a"),
        "the line of the Web UI: {logs}"
    );
    assert_eq!(ui.tokens("GET", STATS), vec![Some(TOKEN.to_owned())]);
    assert_eq!(ui.tokens("GET", LOGS), vec![Some(TOKEN.to_owned())]);
}

/// `test_a_web_ui_that_has_no_token_refuses_both`.
#[tokio::test]
async fn a_web_ui_that_has_no_token_refuses_both_fetches() {
    let (ui, source) = info_for(REMOTE, "", TOKEN).await;
    let info = source.read().await;
    assert_eq!(info["sse_bus"]["error"], json!("sse-stats HTTP 401"));
    assert_eq!(
        info["recent_logs"]["web_ui_meta"]["error"],
        json!("recent-logs HTTP 401")
    );
    assert_eq!(ui.tokens("GET", STATS), vec![None]);
    assert_eq!(ui.tokens("GET", LOGS), vec![None]);
}

/// `test_both_fetches_send_the_token_only_beyond_this_computer`: for each host, what both
/// requests sent.
#[tokio::test]
async fn both_diagnostic_fetches_send_the_token_only_beyond_this_computer() {
    for (host, sent) in [
        ("127.0.0.1", None),
        ("localhost", None),
        ("0.0.0.0", None),
        (REMOTE, Some(TOKEN.to_owned())),
    ] {
        let (ui, source) = info_for(host, TOKEN, "").await;
        source.read().await;
        assert_eq!(ui.tokens("GET", STATS), vec![sent.clone()], "{host}");
        assert_eq!(ui.tokens("GET", LOGS), vec![sent], "{host}");
    }
}

// ---------------------------------------------------------------------------------------------
// A real Web UI on a LAN address
// ---------------------------------------------------------------------------------------------

/// An address of this computer that is not a loopback address, or `None` where there is none.
/// The socket sends nothing: a UDP `connect` only asks the system for the route.
fn lan_address() -> Option<String> {
    let socket = UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    socket.connect(("192.0.2.1", 9)).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(address) if !address.is_loopback() && !address.is_unspecified() => {
            Some(address.to_string())
        }
        _ => None,
    }
}

/// The binary as a Web UI on a LAN address of this computer.
struct RealUi {
    child: Child,
    host: String,
    port: u16,
    home: tempfile::TempDir,
}

impl Drop for RealUi {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl RealUi {
    /// The configuration file of a Web UI on `host` with `token`. The access list names the
    /// address of the test, so that the answer is the one of the token wall and not a `403` for a
    /// network that the list does not know. The address that the system picks may be a tunnel.
    fn config_text(host: &str, token: &str) -> String {
        let mut text = format!(
            "[network_security]\nallowed_networks = [\"127.0.0.0/8\", \"::1/128\", \"{host}/32\"]\n"
        );
        if !token.is_empty() {
            text.push_str(&format!("api_token = \"{token}\"\n"));
        }
        text
    }

    /// Start it with `token` in its configuration file, and wait until it answers.
    async fn start(host: &str, token: &str) -> Self {
        let home = tempfile::tempdir().expect("a home");
        let config = home.path().join("config.toml");
        fs::write(&config, Self::config_text(host, token)).expect("a config");
        // The number comes from the helper of the tests. A listener on `host` that was opened and
        // dropped here would be copied into a child that another test of this program starts at the
        // same moment, and the Web UI would find its port still bound.
        let port = ports::free_port();
        let errors = fs::File::create(home.path().join("stderr")).expect("a log");
        let child = Command::new(env!("CARGO_BIN_EXE_ai-intervention-agent"))
            .args(["web", "--host", host, "--port", &port.to_string()])
            .args(["--prompt", "", "--predefined-options", ""])
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", home.path())
            .env("TMPDIR", home.path())
            .env("LANG", "en_US.UTF-8")
            .env("NO_COLOR", "1")
            .env("AI_INTERVENTION_AGENT_CONFIG_FILE", &config)
            .current_dir(home.path())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::from(errors))
            .spawn()
            .expect("the binary starts");
        let mut ui = Self {
            child,
            host: host.to_owned(),
            port,
            home,
        };
        ui.wait_until_it_answers().await;
        ui
    }

    async fn wait_until_it_answers(&mut self) {
        let client = WebClient::new().expect("a client");
        let target = self.target("");
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            if let Some(status) = self.child.try_wait().expect("the child can be asked") {
                let log = fs::read_to_string(self.home.path().join("stderr")).unwrap_or_default();
                panic!("the Web UI ended ({status}): {log}");
            }
            if client.health(&target).await.is_ok() {
                return;
            }
            assert!(Instant::now() < deadline, "the Web UI never answered");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// The address of the Web UI as a client with `token` in its configuration makes it.
    fn target(&self, token: &str) -> Target {
        let mut config = Config::default();
        configured(&self.host, token)(&mut config);
        config.web_ui.port = i64::from(self.port);
        config.web_ui.http_max_retries = 0;
        let handle = ConfigHandle::new(config);
        target_from(&handle, &|_: &str| None).expect("a target")
    }
}

/// The start of a test that needs a LAN address: the address, or a line that says why not.
fn lan_or_say_so(test: &str) -> Option<String> {
    let address = lan_address();
    if address.is_none() {
        eprintln!("{test}: this computer has no address beyond itself, so the test is skipped");
    }
    address
}

fn error_of(reply: &ai_intervention_agent::mcp::web_client::Reply) -> String {
    reply
        .json()
        .and_then(|body| body["error"].as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// `test_the_client_with_the_hook_is_let_in`.
#[tokio::test]
async fn a_real_web_ui_lets_the_client_with_the_token_in() {
    let Some(lan) = lan_or_say_so("a_real_web_ui_lets_the_client_with_the_token_in") else {
        return;
    };
    let ui = RealUi::start(&lan, TOKEN).await;
    let target = ui.target(TOKEN);
    assert_eq!(target.token.as_deref(), Some(TOKEN));
    let reply = WebClient::new()
        .expect("a client")
        .get(&target, "/api/tasks", None)
        .await
        .expect("an answer");
    assert_eq!(reply.status, 200, "{}", reply.text());
}

/// `test_the_client_without_the_hook_is_refused`.
#[tokio::test]
async fn a_real_web_ui_refuses_the_client_without_the_token() {
    let Some(lan) = lan_or_say_so("a_real_web_ui_refuses_the_client_without_the_token") else {
        return;
    };
    let ui = RealUi::start(&lan, TOKEN).await;
    let mut target = ui.target(TOKEN);
    target.token = None;
    let reply = WebClient::new()
        .expect("a client")
        .get(&target, "/api/tasks", None)
        .await
        .expect("an answer");
    assert_eq!(reply.status, 401);
    assert_eq!(error_of(&reply), "token_required");
}

/// `test_the_client_makes_a_task_and_reads_it_back`.
#[tokio::test]
async fn a_real_web_ui_takes_a_task_gives_it_back_and_closes_it() {
    let Some(lan) = lan_or_say_so("a_real_web_ui_takes_a_task_gives_it_back_and_closes_it") else {
        return;
    };
    let ui = RealUi::start(&lan, TOKEN).await;
    let target = ui.target(TOKEN);
    let client = WebClient::new().expect("a client");
    let created = client
        .create_task(
            &target,
            &json!({
                "task_id": "mcp-task-1",
                "prompt": "A question",
                "predefined_options": [],
                "auto_resubmit_timeout": 0,
            }),
            Duration::from_secs(5),
        )
        .await
        .expect("an answer");
    assert!(
        matches!(created.status, 200 | 201),
        "{} {}",
        created.status,
        created.text()
    );
    let read = client
        .get_task(&target, "mcp-task-1")
        .await
        .expect("an answer");
    assert_eq!(read.status, 200, "{}", read.text());
    let closed = client
        .close_task(&target, "mcp-task-1", Duration::from_secs(5))
        .await
        .expect("an answer");
    assert_eq!(closed.status, 200, "{}", closed.text());
}

/// `test_the_client_renews_its_lease_and_gives_it_back`.
#[tokio::test]
async fn a_real_web_ui_renews_the_lease_and_takes_it_back() {
    let Some(lan) = lan_or_say_so("a_real_web_ui_renews_the_lease_and_takes_it_back") else {
        return;
    };
    let ui = RealUi::start(&lan, TOKEN).await;
    let target = ui.target(TOKEN);
    let client = WebClient::new().expect("a client");
    let renewed = client
        .lease(&target, false, "holder-aaaa")
        .await
        .expect("an answer");
    assert_eq!(renewed.status, 200, "{}", renewed.text());
    let released = client
        .lease(&target, true, "holder-aaaa")
        .await
        .expect("an answer");
    assert_eq!(released.status, 200, "{}", released.text());
}

/// `test_the_client_follows_a_token_that_was_rotated`: the configuration file of the Web UI gets
/// a new token, the Web UI takes it up within a few seconds, and the client that is made from
/// the new token is let in while the old token is refused.
#[tokio::test]
async fn a_real_web_ui_follows_a_token_that_was_rotated() {
    let Some(lan) = lan_or_say_so("a_real_web_ui_follows_a_token_that_was_rotated") else {
        return;
    };
    let ui = RealUi::start(&lan, TOKEN).await;
    let client = WebClient::new().expect("a client");
    let old = ui.target(TOKEN);
    let first = client.get(&old, "/api/tasks", None).await.expect("answer");
    assert_eq!(first.status, 200);

    let path = ui.home.path().join("config.toml");
    fs::write(&path, RealUi::config_text(&ui.host, NEW_TOKEN)).expect("write the config");
    fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .expect("open the config")
        .set_modified(std::time::SystemTime::now() + Duration::from_secs(10))
        .expect("set the modification time");

    // The Web UI looks at the file every 2 seconds. A wrong token counts against the client, and
    // ten of them within a minute lock it out for the rest of the minute, so the test asks
    // slowly.
    let new = ui.target(NEW_TOKEN);
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let reply = client.get(&new, "/api/tasks", None).await.expect("answer");
        if reply.status == 200 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the Web UI never took the new token: {}",
            reply.text()
        );
    }
    let stale = client.get(&old, "/api/tasks", None).await.expect("answer");
    assert_eq!(stale.status, 401);
    assert_eq!(error_of(&stale), "invalid_token");
}

/// `test_a_web_ui_without_a_token_refuses_the_client_with_the_reason`.
#[tokio::test]
async fn a_real_web_ui_without_a_token_says_that_it_has_none() {
    let Some(lan) = lan_or_say_so("a_real_web_ui_without_a_token_says_that_it_has_none") else {
        return;
    };
    let ui = RealUi::start(&lan, "").await;
    let target = ui.target("");
    let reply = WebClient::new()
        .expect("a client")
        .get(&target, "/api/tasks", None)
        .await
        .expect("an answer");
    assert_eq!(reply.status, 401);
    assert_eq!(error_of(&reply), "token_not_configured");
}

/// `test_the_health_check_needs_no_token`.
#[tokio::test]
async fn a_real_web_ui_answers_the_health_check_without_a_token() {
    let Some(lan) = lan_or_say_so("a_real_web_ui_answers_the_health_check_without_a_token") else {
        return;
    };
    let ui = RealUi::start(&lan, TOKEN).await;
    let mut target = ui.target(TOKEN);
    target.token = None;
    let reply = WebClient::new()
        .expect("a client")
        .health(&target)
        .await
        .expect("an answer");
    assert_eq!(reply.status, 200);
}
