//! The MCP binary as a client runs it, with the Web UI that it starts itself.
//!
//! Every test gives the server a home directory, a temp directory, a configuration and a free port
//! of its own. The server logs at `info` into a file, so that a test can count how often a process
//! started the Web UI. The Web UI that it starts is the Rust one, because the manager starts its
//! own binary. That process takes tasks, so a tool call waits for a person. A test plays the
//! person: it answers each task over HTTP, as the page does, and then reads the tool result. The
//! tests look at the processes: who starts the Web UI, who ends it, and what the lease keeper
//! sends. The two tests with a fake Web UI do not answer. The fake takes no task, so their tool
//! call ends with an error at once.

mod service_support;
mod web_peer;

use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use ai_intervention_agent::service::version::own_version;
use aiia_contract::Layout;
use aiia_contract::server::write_config;
use serde_json::{Map, Value, json};
use service_support::world::{Web, free_port};
use tempfile::TempDir;
use tokio::runtime::Runtime;
use web_peer::{http_client, runtime};

const START_LINE: &str = "启动 Web 服务进程:";
const INFO: &str = "info";
/// What the test types into the page.
const ANSWER: &str = "Yes, go.";

fn binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_ai-intervention-agent"))
}

/// Poll until `probe` finds something. `what` says what was awaited, and shows the logs.
fn until<T>(
    within: Duration,
    what: impl Fn() -> String,
    mut probe: impl FnMut() -> Option<T>,
) -> T {
    let deadline = Instant::now() + within;
    loop {
        if let Some(found) = probe() {
            return found;
        }
        assert!(Instant::now() < deadline, "{}", what());
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A state directory and a port, as one IDE window would have them.
struct Room {
    dir: TempDir,
    config: PathBuf,
    port: u16,
    runtime: Runtime,
    http: reqwest::Client,
}

impl Room {
    fn new(port: u16) -> Self {
        let dir = tempfile::Builder::new()
            .prefix("aiia-service-real-")
            .tempdir()
            .expect("state dir");
        for sub in ["home", "tmp"] {
            std::fs::create_dir_all(dir.path().join(sub)).expect("create state subdirectory");
        }
        let layout = Layout::discover().expect("workspace layout");
        let config = dir.path().join("config.toml");
        let mut overlay = Map::new();
        // A tool call must not wait for a retry when the Web UI cannot take its task.
        overlay.insert(
            "web_ui".to_owned(),
            json!({"host": "127.0.0.1", "port": port, "http_max_retries": 0}),
        );
        write_config(&config, &layout.config_template(), &overlay).expect("write config");
        Self {
            dir,
            config,
            port,
            runtime: runtime(),
            http: http_client(),
        }
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    /// The environment of a process in this room: clean, as the contract harness starts it.
    fn env(&self, filter: &str) -> Vec<(&'static str, String)> {
        let sub = |name: &str| self.path().join(name).display().to_string();
        vec![
            (
                "PATH",
                std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_owned()),
            ),
            ("HOME", sub("home")),
            ("TMPDIR", sub("tmp")),
            ("LANG", "en_US.UTF-8".to_owned()),
            ("NO_COLOR", "1".to_owned()),
            (
                "AI_INTERVENTION_AGENT_CONFIG_FILE",
                self.config.display().to_string(),
            ),
            ("RUST_LOG", filter.to_owned()),
        ]
    }

    /// What `/api/health` answers, if anything listens.
    fn health(&self) -> Option<Value> {
        let url = format!("http://127.0.0.1:{}/api/health", self.port);
        self.runtime.block_on(async {
            let reply = self
                .http
                .get(url)
                .timeout(Duration::from_secs(2))
                .send()
                .await
                .ok()?;
            reply.json().await.ok()
        })
    }

    fn wait_for_web_ui(&self, within: Duration) -> Value {
        until(
            within,
            || format!("no Web UI answered on port {}\n{}", self.port, self.logs()),
            || self.health(),
        )
    }

    /// What another MCP process would send to the Web UI: `route` is `lease` or `lease/release`.
    fn lease_call(&self, route: &str, holder: &str) -> Value {
        let url = format!("http://127.0.0.1:{}/api/{route}", self.port);
        self.runtime.block_on(async {
            let reply = self
                .http
                .post(url)
                .json(&json!({"holder": holder}))
                .send()
                .await
                .expect("the Web UI answers a lease call");
            reply.json().await.expect("the answer is JSON")
        })
    }

    /// Answer `count` different tasks of the Web UI on this port, as a person does in the page.
    /// A task that the MCP server has not created yet is awaited. Returns the ids.
    fn answer_tasks(&self, count: usize, within: Duration) -> Vec<String> {
        let deadline = Instant::now() + within;
        let mut answered: Vec<String> = Vec::new();
        while answered.len() < count {
            assert!(
                Instant::now() < deadline,
                "{} of {count} tasks answered\n{}",
                answered.len(),
                self.logs()
            );
            match self.answer_one(&answered) {
                Some(id) => answered.push(id),
                None => std::thread::sleep(Duration::from_millis(50)),
            }
        }
        answered
    }

    /// Answer the first open task that is not in `done`. None when there is no such task yet, or
    /// when the answer was not accepted.
    fn answer_one(&self, done: &[String]) -> Option<String> {
        let base = format!("http://127.0.0.1:{}", self.port);
        self.runtime.block_on(async {
            let list: Value = self
                .http
                .get(format!("{base}/api/tasks"))
                .timeout(Duration::from_secs(2))
                .send()
                .await
                .ok()?
                .json()
                .await
                .ok()?;
            let id = list["tasks"].as_array()?.iter().find_map(|task| {
                let id = task["task_id"].as_str()?;
                let open = task["status"] != "completed";
                (open && !done.iter().any(|seen| seen == id)).then(|| id.to_owned())
            })?;
            let reply: Value = self
                .http
                .post(format!("{base}/api/submit"))
                .json(&json!({"task_id": id, "feedback_text": ANSWER}))
                .timeout(Duration::from_secs(2))
                .send()
                .await
                .ok()?
                .json()
                .await
                .ok()?;
            (reply["status"] == "success").then_some(id)
        })
    }

    fn wait_for_silence(&self, within: Duration) {
        until(
            within,
            || {
                format!(
                    "a Web UI still answers on port {}\n{}",
                    self.port,
                    self.logs()
                )
            },
            || self.health().is_none().then_some(()),
        );
    }

    /// Every log file of the room, for the message of a failed assertion.
    fn logs(&self) -> String {
        let mut text = String::new();
        let mut files: Vec<PathBuf> = std::fs::read_dir(self.path())
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "log"))
            .collect();
        files.push(self.path().join("logs").join("web_ui.log"));
        files.sort();
        for file in files {
            let content = std::fs::read_to_string(&file).unwrap_or_default();
            let lines: Vec<&str> = content.lines().collect();
            let tail = lines[lines.len().saturating_sub(40)..].join("\n");
            text.push_str(&format!("--- {}\n{tail}\n", file.display()));
        }
        text
    }

    /// The pids that the servers of this room say they started.
    fn started_pids(&self) -> Vec<String> {
        let mut pids = Vec::new();
        for entry in std::fs::read_dir(self.path())
            .into_iter()
            .flatten()
            .flatten()
        {
            let path = entry.path();
            if path.extension().is_none_or(|ext| ext != "log") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            for line in text
                .lines()
                .filter(|line| line.contains("Web 服务进程已启动，PID:"))
            {
                if let Some(pid) = line.rsplit("PID: ").next() {
                    pids.push(pid.trim().to_owned());
                }
            }
        }
        pids
    }
}

impl Drop for Room {
    /// A test that failed halfway leaves the Web UI of its server behind. End it.
    fn drop(&mut self) {
        if self.health().is_none() {
            return;
        }
        for pid in self.started_pids() {
            let _ = Command::new("kill").args(["-KILL", &pid]).status();
        }
    }
}

/// An MCP server process with its pipes.
struct Mcp {
    name: String,
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    log: PathBuf,
}

impl Mcp {
    fn start(room: &Room, name: &str, filter: &str) -> Self {
        let log = room.path().join(format!("{name}.log"));
        let mut child = Command::new(binary())
            .env_clear()
            .envs(room.env(filter))
            .current_dir(room.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(File::create(&log).expect("server log")))
            .spawn()
            .expect("spawn the server");
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().expect("stdout");
        let (sender, lines) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        Self {
            name: name.to_owned(),
            child,
            stdin,
            lines,
            log,
        }
    }

    fn send(&mut self, messages: &[Value]) {
        let stdin = self.stdin.as_mut().expect("the input is still open");
        for message in messages {
            writeln!(stdin, "{message}").expect("write to the server");
        }
        stdin.flush().expect("flush");
    }

    /// The handshake and one call of the tool, sent without waiting for anything.
    fn open_and_ask(&mut self, prompt: &str) {
        self.send(&[
            json!({
                "jsonrpc": "2.0", "id": 1, "method": "initialize",
                "params": {"protocolVersion": "2025-11-25", "capabilities": {},
                           "clientInfo": {"name": self.name, "version": "1"}},
            }),
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
            json!({
                "jsonrpc": "2.0", "id": 2, "method": "tools/call",
                "params": {"name": "interactive_feedback", "arguments": {"message": prompt}},
            }),
        ]);
    }

    /// The response with this id.
    fn response(&self, id: u64, within: Duration) -> Value {
        let deadline = Instant::now() + within;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.lines.recv_timeout(left) {
                Ok(line) => {
                    let Ok(value) = serde_json::from_str::<Value>(&line) else {
                        continue;
                    };
                    if value["id"] == id {
                        return value;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    panic!(
                        "{}: no response {id} in time\n{}",
                        self.name,
                        self.log_text()
                    )
                }
                Err(RecvTimeoutError::Disconnected) => {
                    panic!("{}: the output closed\n{}", self.name, self.log_text())
                }
            }
        }
    }

    /// The text of the tool result (the call with id 2), after a call that ended without an error.
    fn answer_text(&self, within: Duration) -> String {
        let reply = self.response(2, within);
        assert_eq!(
            reply["result"]["isError"],
            false,
            "{reply}\n{}",
            self.log_text()
        );
        reply["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    }

    /// The end of the input, as a client that closes the window.
    fn end_input(&mut self) {
        drop(self.stdin.take());
    }

    fn wait(&mut self, within: Duration) -> ExitStatus {
        let deadline = Instant::now() + within;
        loop {
            if let Some(status) = self.child.try_wait().expect("wait for the server") {
                return status;
            }
            assert!(
                Instant::now() < deadline,
                "{}: the server did not end\n{}",
                self.name,
                self.log_text()
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn log_text(&self) -> String {
        std::fs::read_to_string(&self.log).unwrap_or_default()
    }

    fn count(&self, needle: &str) -> usize {
        self.log_text()
            .lines()
            .filter(|line| line.contains(needle))
            .count()
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

/// A Web UI that a test starts by hand, as another MCP process did earlier.
struct Spawned {
    child: Child,
}

impl Spawned {
    fn web_ui(room: &Room) -> Self {
        let log = File::create(room.path().join("hand.out")).expect("log of the Web UI");
        let child = Command::new(binary())
            .arg("web")
            .args(["--host", "127.0.0.1", "--port", &room.port.to_string()])
            .args(["--prompt", "", "--predefined-options", ""])
            .env_clear()
            .envs(room.env("warn"))
            .current_dir(room.path())
            .stdin(Stdio::null())
            .stdout(Stdio::from(log.try_clone().expect("clone")))
            .stderr(Stdio::from(log))
            .spawn()
            .expect("start the Web UI");
        Self { child }
    }
}

impl Drop for Spawned {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

const LONG: Duration = Duration::from_secs(60);

#[test]
fn the_server_starts_the_web_ui_when_none_runs_and_ends_it_at_the_end() {
    let room = Room::new(free_port());
    let mut mcp = Mcp::start(&room, "only", INFO);
    mcp.open_and_ask("Start the Web UI");
    room.answer_tasks(1, LONG);
    assert!(mcp.answer_text(LONG).contains(ANSWER), "{}", room.logs());

    let health = room.wait_for_web_ui(LONG);
    assert_eq!(health["version"], own_version(), "{}", room.logs());
    assert_eq!(mcp.count(START_LINE), 1, "{}", room.logs());

    mcp.end_input();
    assert_eq!(mcp.wait(LONG).code(), Some(0), "{}", room.logs());
    // No other lease is alive, so the server ends the Web UI that it started.
    room.wait_for_silence(Duration::from_secs(15));
    assert_eq!(mcp.count("所有服务进程清理完成"), 1, "{}", room.logs());
}

#[test]
fn the_server_attaches_to_a_web_ui_that_runs_and_leaves_it_running() {
    let room = Room::new(free_port());
    let _web = Spawned::web_ui(&room);
    room.wait_for_web_ui(LONG);

    let mut mcp = Mcp::start(
        &room,
        "guest",
        "warn,ai_intervention_agent::service_manager=debug",
    );
    mcp.open_and_ask("Use the Web UI that runs");
    room.answer_tasks(1, LONG);
    assert!(mcp.answer_text(LONG).contains(ANSWER), "{}", room.logs());
    mcp.end_input();
    assert_eq!(mcp.wait(LONG).code(), Some(0), "{}", room.logs());

    assert_eq!(mcp.count(START_LINE), 0, "{}", room.logs());
    assert_eq!(mcp.count("Web UI 未运行，正在启动"), 0, "{}", room.logs());
    assert_eq!(mcp.count("Web UI 已经在运行"), 1, "{}", room.logs());
    assert!(
        room.health().is_some(),
        "a Web UI that the server did not start must stay\n{}",
        room.logs()
    );
}

#[test]
fn several_servers_at_once_start_the_web_ui_once() {
    const SERVERS: usize = 4;
    let room = Room::new(free_port());
    let mut all: Vec<Mcp> = (0..SERVERS)
        .map(|n| Mcp::start(&room, &format!("window{n}"), INFO))
        .collect();
    for (n, mcp) in all.iter_mut().enumerate() {
        mcp.open_and_ask(&format!("Window {n}"));
    }
    let answered = room.answer_tasks(SERVERS, LONG);
    assert_eq!(answered.len(), SERVERS, "one task for each window");
    for mcp in &all {
        assert!(mcp.answer_text(LONG).contains(ANSWER), "{}", room.logs());
    }
    room.wait_for_web_ui(LONG);

    let starts: usize = all.iter().map(|mcp| mcp.count(START_LINE)).sum();
    assert_eq!(starts, 1, "one process starts it\n{}", room.logs());

    for mcp in &mut all {
        mcp.end_input();
    }
    for mcp in &mut all {
        assert_eq!(mcp.wait(LONG).code(), Some(0), "{}", room.logs());
    }
}

#[test]
fn the_server_replaces_an_older_web_ui_that_no_task_uses() {
    let room = Room::new(free_port());
    let old = Web::start(room.port, Some("0.0.1"), false).expect("the old Web UI listens");

    let mut mcp = Mcp::start(&room, "newer", INFO);
    mcp.open_and_ask("Replace the old one");
    room.answer_tasks(1, LONG);
    assert!(mcp.answer_text(LONG).contains(ANSWER), "{}", room.logs());

    assert_eq!(old.count("POST /api/close"), 1, "{}", room.logs());
    until(
        Duration::from_secs(10),
        || format!("the old Web UI did not end\n{}", room.logs()),
        || old.exited(),
    );
    let health = room.wait_for_web_ui(LONG);
    assert_eq!(health["version"], own_version(), "{}", room.logs());
    assert_eq!(mcp.count(START_LINE), 1, "{}", room.logs());
    assert_eq!(mcp.count("停掉它，换成当前版本"), 1, "{}", room.logs());

    mcp.end_input();
    assert_eq!(mcp.wait(LONG).code(), Some(0), "{}", room.logs());
}

#[test]
fn the_server_renews_its_lease_and_gives_it_back_at_the_end() {
    let room = Room::new(free_port());
    let web = Web::start(room.port, Some(own_version()), true).expect("the Web UI listens");

    let mut mcp = Mcp::start(&room, "holder", INFO);
    mcp.open_and_ask("Hold a lease");
    mcp.response(2, LONG);
    assert_eq!(mcp.count(START_LINE), 0, "the Web UI ran already");

    // The first lease goes out with the first call. The keeper renews it every ten seconds.
    until(
        Duration::from_secs(40),
        || format!("the lease was not renewed: {:?}", web.requests()),
        || (web.count("POST /api/lease") >= 2).then_some(()),
    );
    assert_eq!(web.leases(), 1, "one holder, renewed and not added again");
    assert_eq!(web.count("POST /api/lease/release"), 0);

    mcp.end_input();
    assert_eq!(mcp.wait(LONG).code(), Some(0), "{}", room.logs());
    assert_eq!(
        web.count("POST /api/lease/release"),
        1,
        "{:?}",
        web.requests()
    );
    assert_eq!(web.leases(), 0);
    // It was the last lease, and the fake Web UI was told to start with --exit-when-unused.
    until(
        Duration::from_secs(10),
        || "the Web UI did not end by itself".to_owned(),
        || web.exited(),
    );
}

#[test]
fn the_web_ui_stays_when_a_server_ends_while_another_lease_lives() {
    let room = Room::new(free_port());
    let web = Web::start(room.port, Some(own_version()), true).expect("the Web UI listens");
    // Another window holds a lease. The test plays that window.
    let answer = room.lease_call("lease", "other-window-0001");
    assert_eq!(answer["leases"], 1, "{answer}");

    let mut mcp = Mcp::start(&room, "leaving", INFO);
    mcp.open_and_ask("Leave while another window stays");
    mcp.response(2, LONG);
    // The fake counts the lease when the request arrives. The keeper of the server holds it when
    // the answer arrives, and its log says so at that moment. A release in between has nothing to
    // give back (the Python keeper does the same), so the test waits for the line, not for the
    // fake. Waiting for the fake alone failed once on a loaded Linux container.
    until(
        Duration::from_secs(10),
        || {
            format!(
                "the server did not hold its lease: {:?}\n{}",
                web.requests(),
                mcp.log_text()
            )
        },
        || (mcp.count("已向 Web UI 登记租约") >= 1).then_some(()),
    );
    assert_eq!(web.leases(), 2, "{:?}", web.requests());

    mcp.end_input();
    assert_eq!(mcp.wait(LONG).code(), Some(0), "{}", room.logs());
    assert_eq!(
        web.count("POST /api/lease/release"),
        1,
        "{:?}",
        web.requests()
    );
    assert_eq!(web.leases(), 1, "only the lease of the server went");
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(web.exited(), None, "the Web UI must outlive the server");

    // The other window leaves last, and now the Web UI ends by itself.
    let answer = room.lease_call("lease/release", "other-window-0001");
    assert_eq!(answer["exiting"], true, "{answer}");
    until(
        Duration::from_secs(10),
        || "the Web UI did not end by itself".to_owned(),
        || web.exited(),
    );
}
