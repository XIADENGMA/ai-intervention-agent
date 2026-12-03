//! The Python Web UI as the other party of the manager.
//!
//! The manager starts it through the serve script of the contract harness. That script runs
//! `ai_intervention_agent.web_ui` of the Python baseline with the flags that the manager passes,
//! `--exit-when-unused` among them. So these tests hold the lease rules and the answers of the
//! routes against the code that defines them, not against a fake.
//!
//! One test starts the Python Web UI under another version number, as the leftover of an older
//! release. The number is the only thing that differs from the baseline. The older release itself
//! is not in this checkout.

use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ai_intervention_agent::clock::SystemClock;
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::mcp::web_client::WebClient;
use ai_intervention_agent::mcp::webui::{EnvLookup, WebUiProvider};
use ai_intervention_agent::service::keeper::{LeaseKeeper, TokenSource};
use ai_intervention_agent::service::manager::{ManagedWebUi, Parts, Timing};
use ai_intervention_agent::service::spawn::{
    ChildProcess, Launch, OsSpawner, Spawner, WebUiCommand,
};
use ai_intervention_agent::service::version::own_version;
use aiia_contract::server::write_config;
use aiia_contract::{Layout, Target};
use serde_json::{Map, Value, json};
use tempfile::TempDir;

/// The older release that the leftover Web UI pretends to be.
const OLD_VERSION: &str = "0.0.1";

/// Runs the serve script with the version of the package read as `OLD_VERSION`.
const OLD_RELEASE: &str = r#"import importlib.metadata as metadata
import runpy
import sys

_version = metadata.version


def version(name, *args, **kwargs):
    if name == "ai-intervention-agent":
        return "0.0.1"
    return _version(name, *args, **kwargs)


metadata.version = version
serve = sys.argv[1]
sys.argv = sys.argv[1:]
runpy.run_path(serve, run_name="__main__")
"#;

fn free_port() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    listener.local_addr().expect("address").port()
}

/// A state directory, a port and the paths of the Python baseline.
struct Peer {
    dir: TempDir,
    port: u16,
    python: PathBuf,
    src: PathBuf,
    serve: PathBuf,
    config: PathBuf,
    http: reqwest::Client,
    /// The processes that a manager started, so that a failed test can end them.
    pids: std::sync::Mutex<Vec<u32>>,
}

impl Peer {
    fn new() -> Self {
        let layout = Layout::discover().expect("workspace layout");
        let Target::Oracle {
            python,
            src,
            serve_script,
        } = layout.oracle().expect("the Python oracle")
        else {
            unreachable!("the layout builds an oracle target");
        };
        let dir = tempfile::Builder::new()
            .prefix("aiia-service-python-")
            .tempdir()
            .expect("state dir");
        for sub in ["home", "tmp", "data"] {
            std::fs::create_dir_all(dir.path().join(sub)).expect("create state subdirectory");
        }
        let port = free_port();
        let config = dir.path().join("config.toml");
        let mut overlay = Map::new();
        overlay.insert(
            "web_ui".to_owned(),
            json!({"host": "127.0.0.1", "port": port}),
        );
        write_config(&config, &layout.config_template(), &overlay).expect("write config");
        Self {
            dir,
            port,
            python,
            src,
            serve: serve_script,
            config,
            http: reqwest::Client::builder()
                .no_proxy()
                .build()
                .expect("http client"),
            pids: std::sync::Mutex::new(Vec::new()),
        }
    }

    /// The environment of a Web UI process: clean, with the paths of the baseline.
    fn env(&self) -> Vec<(OsString, OsString)> {
        let sub = |name: &str| self.dir.path().join(name).into_os_string();
        vec![
            ("PATH".into(), std::env::var_os("PATH").unwrap_or_default()),
            ("HOME".into(), sub("home")),
            ("TMPDIR".into(), sub("tmp")),
            ("LANG".into(), "en_US.UTF-8".into()),
            ("NO_COLOR".into(), "1".into()),
            (
                "AI_INTERVENTION_AGENT_CONFIG_FILE".into(),
                self.config.clone().into_os_string(),
            ),
            ("AIIA_ORACLE_SRC".into(), self.src.clone().into_os_string()),
            ("PYTHONPATH".into(), self.src.clone().into_os_string()),
            ("PYTHONUNBUFFERED".into(), "1".into()),
            ("PYTHONDONTWRITEBYTECODE".into(), "1".into()),
        ]
    }

    /// The Python Web UI, as the Python manager would run it.
    fn python_command(&self) -> WebUiCommand {
        WebUiCommand {
            program: self.python.clone(),
            leading: vec![
                self.serve.clone().into_os_string(),
                self.dir.path().as_os_str().to_owned(),
            ],
        }
    }

    /// The Rust Web UI: this crate's binary with its `web` subcommand.
    fn rust_command(&self) -> WebUiCommand {
        WebUiCommand {
            program: PathBuf::from(env!("CARGO_BIN_EXE_ai-intervention-agent")),
            leading: vec![OsString::from("web")],
        }
    }

    fn manager(&self, command: WebUiCommand) -> ManagedWebUi {
        let mut config = Config::default();
        config.web_ui.port = i64::from(self.port);
        config.network_security.bind_interface = "127.0.0.1".to_owned();
        let env: EnvLookup = Arc::new(|_| None);
        let token: TokenSource = Arc::new(String::new);
        ManagedWebUi::new(Parts {
            config: Arc::new(ConfigHandle::new(config)),
            env,
            http: WebClient::new().expect("client"),
            lease: LeaseKeeper::with_options(token, Duration::from_secs(1), None)
                .expect("lease keeper"),
            command,
            spawner: Arc::new(Isolated { env: self.env() }),
            clock: Arc::new(SystemClock::new()),
            // The import of the Python package takes seconds on a busy computer. The contract
            // harness waits forty seconds for it, and so does the manager here.
            timing: Timing {
                start_wait: Duration::from_secs(40),
                start_attempts: 400,
                ..Timing::default()
            },
            data_dir: self.dir.path().to_path_buf(),
            config_file: Some(self.config.clone()),
        })
    }

    /// Note the processes that this manager started.
    async fn remember(&self, manager: &ManagedWebUi) {
        let started = manager.status().await;
        let mut pids = self.pids.lock().expect("pids");
        pids.extend(started.iter().map(|status| status.pid));
    }

    /// A Python Web UI of an "older release", started by hand and without `--exit-when-unused`,
    /// as a person or an older MCP server left it.
    fn start_old_python_web_ui(&self) -> Old {
        let script = self.dir.path().join("old_release.py");
        std::fs::write(&script, OLD_RELEASE).expect("write the wrapper");
        let log = File::create(self.dir.path().join("old.log")).expect("log of the old Web UI");
        let child = Command::new(&self.python)
            .arg(&script)
            .arg(&self.serve)
            .arg(self.dir.path())
            .args(["--host", "127.0.0.1", "--port", &self.port.to_string()])
            .args(["--prompt", "", "--predefined-options", ""])
            .env_clear()
            .envs(self.env())
            .stdin(Stdio::null())
            .stdout(Stdio::from(log.try_clone().expect("clone")))
            .stderr(Stdio::from(log))
            .spawn()
            .expect("start the old Web UI");
        Old { child }
    }

    async fn health(&self) -> Option<Value> {
        let reply = self
            .http
            .get(format!("http://127.0.0.1:{}/api/health", self.port))
            .timeout(Duration::from_secs(2))
            .send()
            .await
            .ok()?;
        reply.json().await.ok()
    }

    async fn wait_for_web_ui(&self, within: Duration) -> Value {
        let deadline = Instant::now() + within;
        loop {
            if let Some(health) = self.health().await {
                return health;
            }
            assert!(
                Instant::now() < deadline,
                "no Web UI answered on port {}\n{}",
                self.port,
                self.logs()
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    async fn wait_for_silence(&self, within: Duration) {
        let deadline = Instant::now() + within;
        while self.health().await.is_some() {
            assert!(
                Instant::now() < deadline,
                "a Web UI still answers on port {}\n{}",
                self.port,
                self.logs()
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// What another MCP process would send to the Web UI: `route` is `lease` or `lease/release`.
    /// `None` when the Web UI does not answer.
    async fn lease_call(&self, route: &str) -> Option<Value> {
        self.http
            .post(format!("http://127.0.0.1:{}/api/{route}", self.port))
            .timeout(Duration::from_secs(2))
            .json(&json!({"holder": PROBE_HOLDER}))
            .send()
            .await
            .ok()?
            .json()
            .await
            .ok()
    }

    /// Wait until the Web UI holds the leases of `managers` managers. The renewal that a start or
    /// an attach sets going can still be on its way, and a release before it has nothing to give
    /// back. A probe with a holder of its own counts the leases: one more than the managers means
    /// that all of theirs are there.
    async fn wait_for_the_leases_of(&self, managers: u64, within: Duration) {
        let deadline = Instant::now() + within;
        loop {
            let answer = self.lease_call("lease").await;
            if answer
                .as_ref()
                .is_some_and(|answer| answer["leases"] == managers + 1)
            {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "the Web UI holds no lease of {managers} managers: {answer:?}\n{}",
                self.logs()
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let answer = self
            .lease_call("lease/release")
            .await
            .expect("the answer to the release of the probe");
        assert_eq!(answer["leases"], managers, "{answer}");
        assert_eq!(answer["exiting"], false, "{answer}");
    }

    fn logs(&self) -> String {
        let mut text = String::new();
        for name in ["old.log", "logs/web_ui.log"] {
            let content = std::fs::read_to_string(self.dir.path().join(name)).unwrap_or_default();
            let lines: Vec<&str> = content.lines().collect();
            let tail = lines[lines.len().saturating_sub(40)..].join("\n");
            text.push_str(&format!("--- {name}\n{tail}\n"));
        }
        text
    }
}

impl Drop for Peer {
    /// A test that failed halfway leaves its Web UI behind. End it while the port still answers.
    fn drop(&mut self) {
        let addr = SocketAddr::from(([127, 0, 0, 1], self.port));
        if TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_err() {
            return;
        }
        let pids = self
            .pids
            .lock()
            .map(|pids| pids.clone())
            .unwrap_or_default();
        for pid in pids {
            let _ = Command::new("kill")
                .args(["-KILL", &pid.to_string()])
                .status();
        }
    }
}

/// Starts the process as the operating system does, in the environment of the peer and not in
/// that of the test. The encoding variable that the manager sets stays.
struct Isolated {
    env: Vec<(OsString, OsString)>,
}

impl Spawner for Isolated {
    fn spawn(&self, mut launch: Launch) -> io::Result<Box<dyn ChildProcess>> {
        let encoding: Vec<(OsString, OsString)> = launch
            .env
            .iter()
            .filter(|(key, _)| key == "PYTHONIOENCODING")
            .cloned()
            .collect();
        launch.env = self.env.iter().cloned().chain(encoding).collect();
        OsSpawner.spawn(launch)
    }
}

/// The Web UI of an older release, which a test started by hand.
struct Old {
    child: Child,
}

impl Old {
    async fn wait_for_exit(&mut self, within: Duration) -> bool {
        let deadline = Instant::now() + within;
        loop {
            if self
                .child
                .try_wait()
                .expect("wait for the old Web UI")
                .is_some()
            {
                return true;
            }
            if Instant::now() > deadline {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
}

impl Drop for Old {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

const LONG: Duration = Duration::from_secs(60);

/// A holder name of a probe. The lease routes take 8 to 64 characters.
const PROBE_HOLDER: &str = "probe-window-0001";

#[tokio::test]
async fn the_python_web_ui_serves_two_servers_and_ends_when_the_last_one_leaves() {
    let peer = Peer::new();
    let first = peer.manager(peer.python_command());
    first
        .ensure_running()
        .await
        .expect("the manager starts the Python Web UI");
    peer.remember(&first).await;
    let health = peer.health().await.expect("the Web UI answers");
    assert_eq!(health["status"], "ok");
    assert_eq!(health["version"], own_version());
    let started = first.status().await;
    assert_eq!(started.len(), 1, "{}", peer.logs());
    assert!(started[0].running);

    // A second window finds that Web UI and starts nothing.
    let second = peer.manager(peer.python_command());
    second.ensure_running().await.expect("the second attaches");
    assert!(second.status().await.is_empty(), "{}", peer.logs());
    peer.wait_for_the_leases_of(2, LONG).await;

    // The first window closes while the second still holds a lease: the Web UI stays.
    let answer = first
        .release_lease()
        .await
        .expect("the answer to a release");
    assert_eq!(answer["leases"], 1, "{answer}");
    assert_eq!(answer["exiting"], false, "{answer}");
    first.cleanup().await;
    assert!(first.status().await.is_empty(), "the process is forgotten");
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(
        peer.health().await.is_some(),
        "the Web UI must outlive the window that started it\n{}",
        peer.logs()
    );

    // The second window was the last one: the Python Web UI ends by itself.
    let answer = second
        .release_lease()
        .await
        .expect("the answer to a release");
    assert_eq!(answer["leases"], 0, "{answer}");
    assert_eq!(answer["exiting"], true, "{answer}");
    peer.wait_for_silence(Duration::from_secs(30)).await;
    second.cleanup().await;
}

#[tokio::test]
async fn an_older_python_web_ui_without_tasks_is_replaced_by_the_rust_one() {
    let peer = Peer::new();
    let mut old = peer.start_old_python_web_ui();
    let health = peer.wait_for_web_ui(LONG).await;
    assert_eq!(health["version"], OLD_VERSION, "{}", peer.logs());

    let manager = peer.manager(peer.rust_command());
    manager
        .ensure_running()
        .await
        .expect("the manager replaces the old Web UI");
    peer.remember(&manager).await;

    assert!(
        old.wait_for_exit(Duration::from_secs(10)).await,
        "the old Web UI must have ended\n{}",
        peer.logs()
    );
    let health = peer.wait_for_web_ui(LONG).await;
    assert_eq!(health["version"], own_version(), "{}", peer.logs());
    let started = manager.status().await;
    assert_eq!(started.len(), 1, "{}", peer.logs());
    assert!(started[0].running);

    // The Rust Web UI keeps leases as the Python one does. This manager holds the only one, so
    // the release leaves none and the Web UI ends by itself.
    peer.wait_for_the_leases_of(1, LONG).await;
    let answer = manager
        .release_lease()
        .await
        .expect("the answer to a release");
    assert_eq!(answer["leases"], 0, "{answer}");
    assert_eq!(answer["exiting"], true, "{answer}");
    manager.cleanup().await;
    peer.wait_for_silence(Duration::from_secs(15)).await;
}

#[tokio::test]
async fn an_older_python_web_ui_with_an_open_task_is_kept() {
    let peer = Peer::new();
    let mut old = peer.start_old_python_web_ui();
    peer.wait_for_web_ui(LONG).await;
    let created = peer
        .http
        .post(format!("http://127.0.0.1:{}/api/tasks", peer.port))
        .json(&json!({"task_id": "keep-me-1", "prompt": "Someone waits for this"}))
        .send()
        .await
        .expect("create a task");
    assert!(created.status().is_success(), "{created:?}");

    let manager = peer.manager(peer.rust_command());
    manager
        .ensure_running()
        .await
        .expect("the manager uses the old Web UI");
    peer.remember(&manager).await;

    assert!(manager.status().await.is_empty(), "no process was started");
    assert!(
        !old.wait_for_exit(Duration::from_secs(2)).await,
        "the old Web UI must stay while a task waits\n{}",
        peer.logs()
    );
    let health = peer.health().await.expect("the old Web UI answers");
    assert_eq!(health["version"], OLD_VERSION);
    // The lease reached it, so the release is answered by the Python Web UI.
    let answer = manager.release_lease().await.expect("an answer");
    assert_eq!(answer["leases"], 0, "{answer}");
    manager.cleanup().await;
}
