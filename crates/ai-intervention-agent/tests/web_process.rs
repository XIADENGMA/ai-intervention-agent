//! The real binary as a Web UI process: what it prints, how a signal ends it, what it keeps for
//! the next start, and what it does when its port is taken.
//!
//! The scenarios of `contract/` prove the routes against Python. These tests prove what only a
//! process shows: the exit status, the two output streams, the files beside the config file and
//! the way a config edit reaches a run that is already going.
//!
//! `POST /api/tasks` belongs to the tasks-write slice and is not in this tree. A task therefore
//! comes from a snapshot file that is written before the start, in the form the queue of Python
//! writes. The same flow through HTTP has to wait for that route.

#![cfg(unix)]

use std::fs::{self, File};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

use serde_json::{Value, json};
use tempfile::TempDir;

/// The line that the process prints when everything is started.
const READY: &str = "🔄 页面将保持打开，可实时更新内容";

/// How long a stop may take. The run ends the lease monitor, mDNS, the notifier and the cleanup
/// task one after the other, and a stream that is still open adds the grace of the server.
const STOP_LIMIT: Duration = Duration::from_secs(20);

/// How long a start may take. A debug build on a busy machine is slow.
const START_LIMIT: Duration = Duration::from_secs(40);

/// Where one Web UI lives: a home, the config file, and the files that the process writes beside
/// the config file. A second run on the same `Home` finds what the run before left.
struct Home {
    dir: TempDir,
}

impl Home {
    fn new() -> Self {
        let home = Self {
            dir: tempfile::tempdir().expect("a home"),
        };
        fs::create_dir(home.work_dir()).expect("a working directory");
        home
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    /// The working directory of the process. It is not the folder of the config file, so a file
    /// that lands in the wrong one is not found where the tests look.
    fn work_dir(&self) -> PathBuf {
        self.path().join("work")
    }

    /// A config file that makes the process say what it does, at the level of INFO.
    fn talk(&self) {
        fs::write(self.config_file(), "[web_ui]\nlog_level = \"INFO\"\n").expect("a config");
    }

    fn config_file(&self) -> PathBuf {
        self.path().join("config.toml")
    }

    /// Where the queue of the process on `port` keeps its snapshot.
    fn snapshot(&self, port: u16) -> PathBuf {
        self.path().join(format!("tasks-{port}.json"))
    }

    /// The config file after someone edited it. Its modification time is set ahead by hand, so
    /// the watcher sees a change whatever the speed of the file system.
    fn edit_config(&self, text: &str) {
        let path = self.config_file();
        fs::write(&path, text).expect("write the config");
        let file = fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .expect("open the config");
        file.set_modified(SystemTime::now() + Duration::from_secs(10))
            .expect("set the modification time");
    }
}

/// A run of the binary and the two files that hold what it printed.
struct Running {
    child: Child,
    port: u16,
    out: PathBuf,
    err: PathBuf,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Running {
    fn stdout(&self) -> String {
        fs::read_to_string(&self.out).unwrap_or_default()
    }

    fn stderr(&self) -> String {
        fs::read_to_string(&self.err).unwrap_or_default()
    }

    /// `kill -s <signal>`. The test code has no `unsafe`, and `kill` is a program on every system
    /// that these tests run on.
    fn send(&self, signal: &str) {
        let status = Command::new("kill")
            .args(["-s", signal, &self.child.id().to_string()])
            .status()
            .expect("kill runs");
        assert!(status.success(), "kill -s {signal} failed");
    }

    /// Wait until the process prints the ready line. The server may not accept yet.
    async fn wait_for_ready_line(&mut self) {
        let deadline = Instant::now() + START_LIMIT;
        while !self.stdout().contains(READY) {
            self.assert_alive("before the ready line");
            assert!(
                Instant::now() < deadline,
                "no ready line in {START_LIMIT:?}: {}",
                self.stderr()
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// Wait until the server answers.
    async fn wait_serving(&mut self) {
        let client = client();
        let url = format!("http://127.0.0.1:{}/api/health", self.port);
        let deadline = Instant::now() + START_LIMIT;
        loop {
            self.assert_alive("before the server answered");
            if client.get(&url).send().await.is_ok() {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "no answer in {START_LIMIT:?}: {}",
                self.stderr()
            );
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    }

    fn assert_alive(&mut self, when: &str) {
        if let Some(status) = self.child.try_wait().expect("the child can be asked") {
            panic!("the process ended {when} ({status}): {}", self.stderr());
        }
    }

    /// Wait for the end of the process and give its exit code. A process that a signal killed
    /// has no code, and counts as -1.
    async fn exit_code(&mut self) -> i32 {
        let deadline = Instant::now() + STOP_LIMIT;
        loop {
            if let Some(status) = self.child.try_wait().expect("the child can be asked") {
                return status.code().unwrap_or(-1);
            }
            assert!(
                Instant::now() < deadline,
                "no end in {STOP_LIMIT:?}: {}",
                self.stderr()
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .build()
        .expect("a client")
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .expect("a free port")
        .local_addr()
        .expect("an address")
        .port()
}

/// The binary as `web` on `port`, with the home as its whole world. `label` names its logs.
fn start(home: &Home, port: u16, label: &str, extra: &[&str]) -> Running {
    launch(home, port, label, "127.0.0.1", extra, &[])
}

/// `start` for another host, and with more variables in the environment of the process.
fn launch(
    home: &Home,
    port: u16,
    label: &str,
    host: &str,
    extra: &[&str],
    env: &[(&str, &str)],
) -> Running {
    let out = home.path().join(format!("{label}.out"));
    let err = home.path().join(format!("{label}.err"));
    let child = Command::new(env!("CARGO_BIN_EXE_ai-intervention-agent"))
        .args(["web", "--host", host, "--port", &port.to_string()])
        .args(["--prompt", "", "--predefined-options", ""])
        .args(extra)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", home.path())
        .env("TMPDIR", home.path())
        .env("LANG", "en_US.UTF-8")
        .env("NO_COLOR", "1")
        .env("AI_INTERVENTION_AGENT_CONFIG_FILE", home.config_file())
        .envs(env.iter().copied())
        .current_dir(home.work_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::from(File::create(&out).expect("a log")))
        .stderr(Stdio::from(File::create(&err).expect("a log")))
        .spawn()
        .expect("the binary starts");
    Running {
        child,
        port,
        out,
        err,
    }
}

/// A snapshot file as the queue of Python writes it, with one task that waits for an answer.
fn snapshot_text(task_id: &str, prompt: &str, timeout: i64) -> String {
    let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Micros, false);
    json!({
        "version": 1,
        "active_task_id": task_id,
        "tasks": [{
            "task_id": task_id,
            "prompt": prompt,
            "predefined_options": ["yes", "no"],
            "predefined_options_defaults": [false, false],
            "auto_resubmit_timeout": timeout,
            "auto_resubmit_timeout_explicit": false,
            "created_at": now,
            "status": "active",
        }],
        "saved_at": now,
    })
    .to_string()
}

/// `GET /api/tasks`.
async fn list_tasks(port: u16) -> Value {
    client()
        .get(format!("http://127.0.0.1:{port}/api/tasks"))
        .send()
        .await
        .expect("an answer")
        .json()
        .await
        .expect("JSON")
}

/// `GET /api/config`. The first read registers the callback that carries a new countdown to the
/// open tasks, as in Python.
async fn read_config_page(port: u16) -> Value {
    client()
        .get(format!("http://127.0.0.1:{port}/api/config"))
        .send()
        .await
        .expect("an answer")
        .json()
        .await
        .expect("JSON")
}

async fn task_ids(port: u16) -> Vec<String> {
    list_tasks(port).await["tasks"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|task| task["task_id"].as_str().expect("an id").to_owned())
        .collect()
}

/// `GET /api/events`. The bus has the new reader once the head of the answer is here.
async fn open_events(port: u16) -> reqwest::Response {
    let reply = client()
        .get(format!("http://127.0.0.1:{port}/api/events"))
        .send()
        .await
        .expect("the stream opens");
    assert_eq!(reply.status(), 200);
    reply
}

/// Read the stream until `marker` has come, and give what was read.
async fn read_until(stream: &mut reqwest::Response, marker: &str, limit: Duration) -> String {
    let deadline = Instant::now() + limit;
    let mut seen = String::new();
    while !seen.contains(marker) {
        let left = deadline.saturating_duration_since(Instant::now());
        match tokio::time::timeout(left, stream.chunk()).await {
            Ok(Ok(Some(bytes))) => seen.push_str(&String::from_utf8_lossy(&bytes)),
            other => panic!("{marker:?} did not come ({other:?}). What came:\n{seen}"),
        }
    }
    seen
}

#[tokio::test]
async fn a_stop_signal_ends_the_run_with_status_zero_and_the_summary() {
    // The last case keeps a stream open. Python ends its server with the stream still there.
    let cases = [("TERM", false), ("INT", false), ("TERM", true)];
    for (signal, stream) in cases {
        let label = format!("{signal}, stream open: {stream}");
        let home = Home::new();
        let port = free_port();
        let mut run = start(&home, port, "run", &[]);
        // The signal follows the ready line at once, before the server has to be up. The handler
        // is set before that line is printed, so the run must end by its own way.
        run.wait_for_ready_line().await;
        let _open = if stream {
            run.wait_serving().await;
            Some(open_events(port).await)
        } else {
            None
        };
        run.send(signal);

        let code = run.exit_code().await;
        let out = run.stdout();
        assert_eq!(code, 0, "{label}: {}", run.stderr());
        let head = format!("\nWeb 反馈界面已启动\n请在浏览器中打开：http://127.0.0.1:{port}\n");
        assert!(out.starts_with(&head), "{label}: {out:?}");
        // A machine on WSL adds a line between these two. No other machine does.
        let tail = format!("{READY}\n\n\n收到反馈:\n");
        assert!(out.ends_with(&tail), "{label}: {out:?}");
    }
}

#[tokio::test]
async fn a_session_over_ssh_or_in_wsl_gets_the_hint_for_a_loopback_host() {
    // The process asks its own environment, and only when the host is a loopback name. The
    // other hosts cannot be tried here: a host that is open to the network starts mDNS.
    let cases = [
        (
            "127.0.0.1",
            "SSH_CONNECTION",
            "⚠ 检测到 SSH 会话（source=SSH_CONNECTION）",
        ),
        (
            "localhost",
            "SSH_CLIENT",
            "⚠ 检测到 SSH 会话（source=SSH_CLIENT）",
        ),
        (
            "localhost",
            "WSL_DISTRO_NAME",
            "ℹ 检测到 WSL 环境（source=WSL_DISTRO_NAME）",
        ),
    ];
    for (host, variable, line) in cases {
        let label = format!("{host} with {variable}");
        let home = Home::new();
        let port = free_port();
        let mut run = launch(&home, port, "run", host, &[], &[(variable, "x y z")]);
        run.wait_for_ready_line().await;
        let out = run.stdout();
        run.send("TERM");

        assert_eq!(run.exit_code().await, 0, "{label}: {}", run.stderr());
        assert!(out.contains(line), "{label}: {out:?}");
    }
}

#[tokio::test]
async fn the_answer_goes_to_the_output_file_when_one_is_asked_for() {
    // `~` leads to the home of the process, and the folders above the file are made.
    let cases = [("deep/er/answer.json", false), ("~/own/answer.json", true)];
    for (name, tilde) in cases {
        let home = Home::new();
        let port = free_port();
        let path = if tilde {
            name.to_owned()
        } else {
            home.path().join(name).to_string_lossy().into_owned()
        };
        let mut run = start(&home, port, "run", &["--output-file", &path]);
        run.wait_serving().await;
        run.send("TERM");

        assert_eq!(run.exit_code().await, 0, "{name}: {}", run.stderr());
        let written = home.path().join(name.trim_start_matches("~/"));
        assert_eq!(
            fs::read_to_string(&written).expect("the file"),
            "{\n  \"user_input\": \"\",\n  \"selected_options\": [],\n  \"images\": []\n}",
            "{name}"
        );
        let out = run.stdout();
        assert!(
            !out.contains("收到反馈"),
            "{name}: the summary is for the terminal: {out:?}"
        );
        assert!(out.ends_with(&format!("{READY}\n\n")), "{name}: {out:?}");
    }
}

#[tokio::test]
async fn an_output_file_that_cannot_be_written_ends_the_run_with_status_one() {
    let home = Home::new();
    let port = free_port();
    // A file stands where the folder of the answer should be. Python stops with a traceback and
    // the status 1 here. This run says one line.
    fs::write(home.path().join("in-the-way"), "x").expect("a file");
    let path = home.path().join("in-the-way/answer.json");
    let mut run = start(
        &home,
        port,
        "run",
        &["--output-file", &path.to_string_lossy()],
    );
    run.wait_serving().await;
    run.send("TERM");

    assert_eq!(run.exit_code().await, 1, "{}", run.stderr());
    assert!(run.stderr().contains("cannot write"), "{}", run.stderr());
    assert!(!run.stdout().contains("收到反馈"), "{}", run.stdout());
}

#[tokio::test]
async fn the_config_stops_before_the_queue_cleanup() {
    // Python ends the notifier, the config and the queue cleanup in that order, from `atexit`.
    // The notifier says nothing. The other two say it at INFO, and that shows the order.
    let home = Home::new();
    home.talk();
    let port = free_port();
    let mut run = start(&home, port, "run", &[]);
    run.wait_serving().await;
    run.send("TERM");
    assert_eq!(run.exit_code().await, 0, "{}", run.stderr());

    let said = run.stderr();
    let config = said
        .find("config file watcher stopped")
        .unwrap_or_else(|| panic!("the config did not say that it stopped: {said}"));
    let cleanup = said
        .find("task cleanup stopped")
        .unwrap_or_else(|| panic!("the cleanup did not say that it stopped: {said}"));
    assert!(config < cleanup, "{said}");
}

#[tokio::test]
async fn a_task_that_waits_is_still_there_after_a_stop_and_a_start() {
    let home = Home::new();
    home.talk();
    let port = free_port();
    fs::write(
        home.snapshot(port),
        snapshot_text("kept-1", "Is the build green?", 240),
    )
    .expect("seed the snapshot");

    let mut first = start(&home, port, "first", &[]);
    first.wait_serving().await;
    assert_eq!(
        task_ids(port).await,
        ["kept-1"],
        "the first start restores it"
    );
    first.send("TERM");
    assert_eq!(first.exit_code().await, 0, "{}", first.stderr());

    // A stop keeps the file. Only an answer or a drop of the last task takes the task out of it.
    let kept = fs::read_to_string(home.snapshot(port)).expect("the snapshot is still there");
    let kept: Value = serde_json::from_str(&kept).expect("JSON");
    assert_eq!(kept["tasks"][0]["task_id"], "kept-1");

    let mut second = start(&home, port, "second", &[]);
    second.wait_serving().await;
    assert!(
        second
            .stderr()
            .contains("restored 1 unfinished tasks from the snapshot file"),
        "a restore is logged at INFO: {}",
        second.stderr()
    );
    let listed = list_tasks(port).await;
    assert_eq!(listed["stats"]["total"], 1);
    assert_eq!(listed["tasks"][0]["task_id"], "kept-1");
    assert_eq!(listed["tasks"][0]["prompt"], "Is the build green?");
    assert_eq!(listed["tasks"][0]["status"], "active");
    second.send("TERM");
    assert_eq!(second.exit_code().await, 0, "{}", second.stderr());
}

#[tokio::test]
async fn a_process_on_another_port_does_not_take_the_tasks_of_this_one() {
    let home = Home::new();
    let port = free_port();
    fs::write(
        home.snapshot(port),
        snapshot_text("kept-1", "Is the build green?", 240),
    )
    .expect("seed the snapshot");

    let other = free_port();
    let mut run = start(&home, other, "other", &[]);
    run.wait_serving().await;
    assert!(task_ids(other).await.is_empty());
    run.send("TERM");
    assert_eq!(run.exit_code().await, 0, "{}", run.stderr());
    assert!(
        home.snapshot(port).exists(),
        "the file of the other port is left alone"
    );
}

#[tokio::test]
async fn a_port_in_use_stops_the_start_with_status_one_and_the_words_of_werkzeug() {
    let home = Home::new();
    home.talk();
    let holder = TcpListener::bind("127.0.0.1:0").expect("a port to hold");
    let port = holder.local_addr().expect("an address").port();
    fs::write(
        home.snapshot(port),
        snapshot_text("kept-1", "Is the build green?", 240),
    )
    .expect("seed the snapshot");

    let mut run = start(&home, port, "run", &[]);
    let code = run.exit_code().await;
    let said = run.stderr();
    let lines: Vec<&str> = said.lines().collect();

    assert_eq!(code, 1, "{said}");
    // The log may add lines before and after. The two lines of Werkzeug stay together.
    let at = lines
        .iter()
        .position(|line| *line == "Address already in use")
        .unwrap_or_else(|| panic!("no line for the port in use: {said}"));
    assert_eq!(
        lines.get(at + 1).copied(),
        Some(
            format!(
                "Port {port} is in use by another program. Either identify and stop that program, or start the server with a different port."
            )
            .as_str()
        ),
        "{said}"
    );
    assert_eq!(
        run.stdout(),
        "",
        "nothing is announced for a start that fails"
    );
    assert!(
        !said.contains("restored"),
        "a start that fails must not take the tasks of the run that holds the port: {said}"
    );
    drop(holder);
}

#[tokio::test]
async fn an_edit_of_the_config_file_reaches_the_events_and_the_open_tasks() {
    let home = Home::new();
    let port = free_port();
    fs::write(home.config_file(), "[feedback]\nfrontend_countdown = 240\n").expect("a config");
    fs::write(
        home.snapshot(port),
        snapshot_text("kept-1", "Is the build green?", 240),
    )
    .expect("seed the snapshot");

    let mut run = start(&home, port, "run", &[]);
    run.wait_serving().await;
    let mut events = open_events(port).await;
    assert_eq!(read_config_page(port).await["auto_resubmit_timeout"], 240);
    assert_eq!(
        list_tasks(port).await["tasks"][0]["auto_resubmit_timeout"],
        240
    );

    home.edit_config("[feedback]\nfrontend_countdown = 300\n");
    let seen = read_until(&mut events, "config_changed", Duration::from_secs(30)).await;
    assert!(seen.contains("config_file_modified"), "{seen}");

    // The callback of the timeout runs right after the one of the event.
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let timeout = list_tasks(port).await["tasks"][0]["auto_resubmit_timeout"].clone();
        if timeout == 300 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the open task still has {timeout}: {}",
            run.stderr()
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    run.send("TERM");
    assert_eq!(run.exit_code().await, 0, "{}", run.stderr());
}
