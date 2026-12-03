//! A real Web UI process that the MCP server starts leaves when its last lease is gone. The Python
//! tests are `tests/test_web_ui_exits_by_itself.py` (7 cases).
//!
//! Python starts `web_ui.py` as a process and looks at whether it is still there. These tests
//! start the binary as `web` the same way, talk to it over the loopback, and look at the process.
//!
//! Where each case is locked:
//!
//! - `test_it_stays_while_a_lease_is_left_and_leaves_with_the_last_one`,
//!   `test_a_lease_that_comes_back_in_time_keeps_it` and
//!   `test_it_stays_after_the_last_release`: the scenarios `service_web_lease_exit_on_release`,
//!   `service_web_lease_exit_cancelled` and `service_web_lease_release`. They run the same
//!   requests against Python and against this binary, compare every answer, and wait for the exit
//!   of the process (`expect_exit`) or for it to stay (`still_up`, `still_running`).
//! - `test_it_leaves_although_the_process_that_started_it_ignores_sigint`:
//!   `it_leaves_although_the_process_that_started_it_ignores_sigint`. The first half of the Python
//!   case is a check of the test: SIGINT must do nothing to the process, or the case proves
//!   nothing. That half has no twin. The Python Web UI installs no SIGINT handler, so an ignore
//!   that its starter set stays. The Rust one asks `tokio` for SIGINT, and a handler replaces an
//!   inherited ignore, so `kill -INT` stops it. Nothing in the exit path sends a signal here: the
//!   last release stops the server directly. That is the part that the case protects, and it
//!   is asserted as Python asserts it.
//! - `test_it_gives_its_lease_back_when_it_ends`: `service_real.rs`,
//!   `the_web_ui_stays_when_a_server_ends_while_another_lease_lives`. The program that only uses
//!   the Web UI is the MCP binary there, and the count drops by one at once when it ends.
//! - `TestTheKeeperAgainstARealWebUi`: `the_keeper_takes_a_lease_renews_it_and_gives_it_back` and
//!   `the_last_keeper_to_release_ends_the_web_ui`. The keeper is the real one, the Web UI is the
//!   real process. Python reads `_leased_url` to know that the keeper holds its lease. The keeper
//!   here has no such field, so the test asks the Web UI: a second holder that renews sees two
//!   leases once the keeper's one is in.

#![cfg(unix)]

mod service_gap_support;
mod service_support;

use std::fs::{self, File};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ai_intervention_agent::service::keeper::{LeaseKeeper, TokenSource};
use serde_json::{Value, json};
use service_gap_support::target_on;
use service_support::world::free_port;
use tempfile::TempDir;

const HOLDER_A: &str = "process-a-0001";
const HOLDER_B: &str = "process-b-0002";
const PROBE: &str = "process-probe-0003";

/// How long a start may take. A debug build on a busy machine is slow.
const START_LIMIT: Duration = Duration::from_secs(60);

/// A Web UI process that the test started, and the folder that it lives in.
struct WebUiProcess {
    child: Child,
    port: u16,
    log: PathBuf,
    client: reqwest::Client,
    _home: TempDir,
}

impl Drop for WebUiProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl WebUiProcess {
    /// `start_web_ui(exit_when_unused=..., ignore_sigint=...)`. With `ignore_sigint` the process
    /// is started by a shell that ignores SIGINT first: a background job of a script that is not
    /// interactive does that, and an ignore survives the `exec`.
    async fn start(exit_when_unused: bool, ignore_sigint: bool) -> Self {
        let home = tempfile::tempdir().expect("a home");
        let port = free_port();
        let log = home.path().join(format!("web_ui_{port}.log"));
        let binary = env!("CARGO_BIN_EXE_ai-intervention-agent");
        let port_text = port.to_string();
        let web_args = [
            "web",
            "--prompt",
            "",
            "--predefined-options",
            "",
            "--host",
            "127.0.0.1",
            "--port",
            port_text.as_str(),
        ];
        let mut command = if ignore_sigint {
            let mut shell = Command::new("/bin/sh");
            shell.args(["-c", r#"trap '' INT; exec "$0" "$@""#, binary]);
            shell
        } else {
            Command::new(binary)
        };
        command.args(web_args);
        if exit_when_unused {
            command.arg("--exit-when-unused");
        }
        let child = command
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", home.path())
            .env("TMPDIR", home.path())
            .env("LANG", "en_US.UTF-8")
            .env("NO_COLOR", "1")
            .env(
                "AI_INTERVENTION_AGENT_CONFIG_FILE",
                home.path().join("config.toml"),
            )
            .current_dir(home.path())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::from(File::create(&log).expect("a log")))
            .spawn()
            .expect("the binary starts");
        let mut web = Self {
            child,
            port,
            log,
            client: reqwest::Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(5))
                .build()
                .expect("a client"),
            _home: home,
        };
        let deadline = Instant::now() + START_LIMIT;
        while !web.healthy().await {
            assert!(
                web.alive() && Instant::now() < deadline,
                "the Web UI did not start (exit code {:?}):\n{}",
                web.child.try_wait().ok().flatten().and_then(|s| s.code()),
                web.log_tail()
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        web
    }

    fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn log_tail(&self) -> String {
        let text = fs::read_to_string(&self.log).unwrap_or_default();
        let start = text.len().saturating_sub(2000);
        text.get(start..).unwrap_or_default().to_owned()
    }

    /// `post(path, holder)`: the answer of a lease route.
    async fn post(&self, path: &str, holder: &str) -> Value {
        self.client
            .post(format!("{}{path}", self.url()))
            .json(&json!({ "holder": holder }))
            .send()
            .await
            .expect("the Web UI answers")
            .error_for_status()
            .expect("a good status")
            .json()
            .await
            .expect("a JSON answer")
    }

    async fn healthy(&self) -> bool {
        match self
            .client
            .get(format!("{}/api/health", self.url()))
            .send()
            .await
        {
            Ok(answer) => answer.status() == 200,
            Err(_) => false,
        }
    }

    /// `exited_within(seconds)`.
    async fn exited_within(&mut self, limit: Duration) -> bool {
        let deadline = Instant::now() + limit;
        loop {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// `port_is_free()`: nothing accepts a connection.
    fn port_is_free(&self) -> bool {
        let address = SocketAddr::from(([127, 0, 0, 1], self.port));
        TcpStream::connect_timeout(&address, Duration::from_secs(1)).is_err()
    }
}

/// `LeaseKeeper(renew_seconds=0.2)`.
fn keeper() -> LeaseKeeper {
    let token: TokenSource = Arc::new(String::new);
    LeaseKeeper::with_options(token, Duration::from_millis(200), None).expect("keeper")
}

/// Wait until the keeper's lease is in. `holder` renews until it sees two leases: its own and the
/// keeper's. Python reads the keeper's `_leased_url` for this.
async fn until_the_keeper_holds_a_lease(web: &WebUiProcess, holder: &str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut seen = 0;
    while seen < 2 && Instant::now() < deadline {
        seen = web.post("/api/lease", holder).await["leases"]
            .as_i64()
            .unwrap_or(0);
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(seen, 2, "the keeper took no lease");
}

#[tokio::test]
async fn it_leaves_although_the_process_that_started_it_ignores_sigint() {
    let mut web = WebUiProcess::start(true, true).await;
    web.post("/api/lease", HOLDER_A).await;

    let last = web.post("/api/lease/release", HOLDER_A).await;

    assert_eq!(last, json!({"status": "ok", "leases": 0, "exiting": true}));
    assert!(
        web.exited_within(Duration::from_secs(30)).await,
        "{}",
        web.log_tail()
    );
    assert!(web.port_is_free());
}

#[tokio::test]
async fn the_keeper_takes_a_lease_renews_it_and_gives_it_back() {
    let mut web = WebUiProcess::start(true, false).await;
    let keeper = keeper();
    keeper.keep(&target_on("127.0.0.1", web.port));
    // Another process holds a lease too, and sees both.
    until_the_keeper_holds_a_lease(&web, HOLDER_B).await;

    let answer = keeper.release().await;

    assert_eq!(
        answer,
        Some(json!({"status": "ok", "leases": 1, "exiting": false}))
    );
    assert!(!web.exited_within(Duration::from_secs(2)).await);
    let last = web.post("/api/lease/release", HOLDER_B).await;
    assert_eq!(last["exiting"], true);
    assert!(web.exited_within(Duration::from_secs(30)).await);
    keeper.abandon();
}

#[tokio::test]
async fn the_last_keeper_to_release_ends_the_web_ui() {
    let mut web = WebUiProcess::start(true, false).await;
    let keeper = keeper();
    keeper.keep(&target_on("127.0.0.1", web.port));
    until_the_keeper_holds_a_lease(&web, PROBE).await;
    // The probe leaves again, so that the keeper is the only holder.
    let probe_left = web.post("/api/lease/release", PROBE).await;
    assert_eq!(
        probe_left,
        json!({"status": "ok", "leases": 1, "exiting": false})
    );

    let answer = keeper.release().await;

    assert_eq!(
        answer,
        Some(json!({"status": "ok", "leases": 0, "exiting": true}))
    );
    assert!(web.exited_within(Duration::from_secs(30)).await);
    keeper.abandon();
}
