//! What the end-to-end tests share.
//!
//! An e2e test starts the real binary as an MCP server and as a Web UI, and plays the MCP client
//! and the user from outside. Three things are the same in every test.
//!
//! * The rig. Every process of a test gets a `PATH` that holds one directory, with a `python` and
//!   a `python3` that write a line to a file and exit 127. The product is Rust. A test fails when
//!   one of the two was called. A process also gets no `PYTHONPATH` and no virtual environment,
//!   because the environment of a process is built from nothing. A test that needs another tool
//!   from `PATH`, an editor for example, puts a fake of it in the same directory with
//!   [`Rig::fake_tool`] and says so.
//! * The room. A state directory, a home, a temp directory and a port that no other test uses.
//! * The story. One line per test in the file that `cargo xtask e2e` reads for its table.

// Every test crate compiles this file on its own and uses a part of it.
#![allow(dead_code)]

pub mod events;
pub mod older;

#[path = "../ports/mod.rs"]
mod ports;

use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use aiia_contract::Layout;
use aiia_contract::server::write_config;
use base64::Engine as _;
use reqwest::blocking::{Client, multipart};
use rustix::process::{Pid, Signal, kill_process, test_kill_process};
use serde_json::{Map, Value, json};
use tempfile::TempDir;

/// How long a wait lasts before a test gives up. A debug build on a busy computer is slow.
pub const LONG: Duration = Duration::from_secs(90);

/// How long a process may take to end after a signal.
pub const STOP_LIMIT: Duration = Duration::from_secs(30);

/// How often a wait looks again.
const POLL: Duration = Duration::from_millis(100);

/// How often a wait looks at a route that limits the requests. The list of tasks allows 300 a
/// minute for each client and the lease routes 600, so a long wait must stay below five a second.
pub const GENTLE_POLL: Duration = Duration::from_millis(250);

/// The line of an MCP process when it starts a Web UI.
pub const START_LINE: &str = "启动 Web 服务进程:";

/// The line of an MCP process with the pid of the Web UI that it started.
pub const PID_LINE: &str = "Web 服务进程已启动，PID:";

/// A log filter that shows what the MCP process does.
pub const INFO: &str = "info";

/// The same, with the debug lines of the service manager.
pub const MANAGER_DEBUG: &str = "info,ai_intervention_agent::service_manager=debug";

/// What the test types into the page when the words do not matter.
pub const ANSWER: &str = "Yes, go.";

pub fn binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_ai-intervention-agent"))
}

/// A port for a start. `ports` explains why it is not a `bind("127.0.0.1:0")` that is dropped.
pub fn free_port() -> u16 {
    ports::free_port()
}

/// Does anything listen on the port? A connection tells it without a request, so the rate limit
/// of the Web UI is not in the way.
pub fn port_open(port: u16) -> bool {
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    TcpStream::connect_timeout(&address, Duration::from_millis(500)).is_ok()
}

pub fn seconds_since(start: Instant) -> f64 {
    start.elapsed().as_secs_f64()
}

/// Poll until `probe` finds something. `what` says what was awaited, and it shows the logs.
pub fn until<T>(
    within: Duration,
    what: impl Fn() -> String,
    probe: impl FnMut() -> Option<T>,
) -> T {
    until_every(POLL, within, what, probe)
}

/// [`until`] with a period of the caller, for a probe that sends requests.
pub fn until_every<T>(
    period: Duration,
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
        std::thread::sleep(period);
    }
}

/// Check that `holds` stays true for `window`. This is how a test shows that a thing does not
/// happen, with a window that ends.
pub fn stays_true_for(
    window: Duration,
    what: impl Fn() -> String,
    mut holds: impl FnMut() -> bool,
) {
    let end = Instant::now() + window;
    while Instant::now() < end {
        assert!(holds(), "{}", what());
        std::thread::sleep(POLL);
    }
    assert!(holds(), "{}", what());
}

fn pid_of(pid: u32) -> Pid {
    i32::try_from(pid)
        .ok()
        .and_then(Pid::from_raw)
        .expect("a process id")
}

/// Send a signal to a process. A process that is gone is not an error.
pub fn send_signal(pid: u32, signal: Signal) {
    let _ = kill_process(pid_of(pid), signal);
}

/// Does the process run? A process that ended and was not waited for yet is a zombie. Signal 0
/// still reaches it, though nothing runs. On Linux its state says so. This matters for a Web UI
/// whose parent was killed: the system hands it to the first process of the machine, and a
/// container whose first process does not wait for orphans keeps it as a zombie for good.
pub fn is_alive(pid: u32) -> bool {
    test_kill_process(pid_of(pid)).is_ok() && !is_zombie(pid)
}

#[cfg(target_os = "linux")]
fn is_zombie(pid: u32) -> bool {
    // `/proc/<pid>/stat` reads `pid (name) S ...`. The name may hold a `)`, so the state is the
    // first letter after the last one.
    fs::read_to_string(format!("/proc/{pid}/stat"))
        .ok()
        .and_then(|stat| {
            let rest = stat.get(stat.rfind(')')? + 1..)?;
            Some(rest.trim_start().starts_with('Z'))
        })
        .unwrap_or(false)
}

#[cfg(not(target_os = "linux"))]
fn is_zombie(_pid: u32) -> bool {
    false
}

/// The pids that a log names as started Web UIs, oldest first.
pub fn started_web_ui_pids(log: &str) -> Vec<u32> {
    log.lines()
        .filter(|line| line.contains(PID_LINE))
        .filter_map(|line| line.rsplit("PID: ").next()?.trim().parse().ok())
        .collect()
}

fn read_lossy(path: &Path) -> String {
    String::from_utf8_lossy(&fs::read(path).unwrap_or_default()).into_owned()
}

fn tail(path: &Path, lines: usize) -> String {
    let text = read_lossy(path);
    let all: Vec<&str> = text.lines().collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

fn client() -> Client {
    Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(10))
        .build()
        .expect("an HTTP client")
}

/// The directory that is the whole `PATH` of every process of a test.
pub struct Rig {
    bin: PathBuf,
    calls: PathBuf,
}

impl Rig {
    pub fn new(root: &Path) -> Self {
        let rig = Self {
            bin: root.join("rig-bin"),
            calls: root.join("python-calls.txt"),
        };
        fs::create_dir(&rig.bin).expect("the directory of the rig");
        fs::write(&rig.calls, "").expect("the file of the calls");
        for name in ["python", "python3"] {
            let body = format!(
                "printf '%s\\n' \"{name} $*\" >> '{}'\nexit 127",
                rig.calls.display()
            );
            rig.fake_tool(name, &body);
        }
        rig
    }

    /// A fake of a tool that a test needs on `PATH`. `body` is a shell script.
    pub fn fake_tool(&self, name: &str, body: &str) {
        let path = self.bin.join(name);
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("a fake tool");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("a fake tool mode");
    }

    /// The value of `PATH` for every process of the test.
    pub fn path(&self) -> &Path {
        &self.bin
    }

    /// What the fakes wrote: one line for each call.
    pub fn python_calls(&self) -> String {
        read_lossy(&self.calls)
    }

    /// Forget the calls. Only the test of the rig itself calls Python on purpose.
    pub fn forget_calls(&self) {
        fs::write(&self.calls, "").expect("the file of the calls");
    }

    pub fn assert_untouched(&self) {
        let calls = self.python_calls();
        assert!(
            calls.is_empty(),
            "a process of the test called Python, and the product has none:\n{calls}"
        );
    }
}

/// One line in the report file when the test ends. `cargo xtask e2e` sets `AIIA_E2E_REPORT`.
pub struct Story {
    id: &'static str,
    title: &'static str,
    begun: Instant,
    skipped: Option<String>,
}

impl Story {
    fn begin(id: &'static str, title: &'static str) -> Self {
        Self {
            id,
            title,
            begun: Instant::now(),
            skipped: None,
        }
    }
}

impl Drop for Story {
    fn drop(&mut self) {
        let result = match (&self.skipped, std::thread::panicking()) {
            (_, true) => "fail",
            (Some(_), false) => "skip",
            (None, false) => "pass",
        };
        let Some(path) = std::env::var_os("AIIA_E2E_REPORT") else {
            return;
        };
        // A line is a story and a tab ends a field, so the note may hold neither.
        let note = self.skipped.as_deref().unwrap_or_default();
        let line = format!(
            "{}\t{result}\t{}\t{}\t{}\n",
            self.id,
            self.begun.elapsed().as_millis(),
            self.title,
            note.replace(['\t', '\n'], " ")
        );
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = file.write_all(line.as_bytes());
        }
    }
}

/// What a person sends from the page for one task: fields, and files for the images.
#[derive(Debug, Clone, Default)]
pub struct Answer {
    fields: Vec<(String, String)>,
    files: Vec<AnswerFile>,
}

#[derive(Debug, Clone)]
struct AnswerFile {
    name: String,
    file_name: Option<String>,
    content_type: Option<String>,
    bytes: Vec<u8>,
}

impl Answer {
    pub fn text(text: &str) -> Self {
        Self {
            fields: vec![("feedback_text".to_owned(), text.to_owned())],
            files: Vec::new(),
        }
    }

    /// The `answer` step of an MCP scenario: a urlencoded `form`, or a `multipart` with files.
    pub fn from_step(step: &Value) -> Self {
        let mut answer = Self::default();
        if let Some(form) = step["form"].as_object() {
            for (name, value) in form {
                let text = value.as_str().expect("a text field");
                answer.fields.push((name.clone(), text.to_owned()));
            }
        }
        for part in step["multipart"].as_array().into_iter().flatten() {
            let name = part["name"].as_str().expect("a part name").to_owned();
            if let Some(data) = part["base64"].as_str() {
                answer.files.push(AnswerFile {
                    name,
                    file_name: part["filename"].as_str().map(str::to_owned),
                    content_type: part["content_type"].as_str().map(str::to_owned),
                    bytes: base64::engine::general_purpose::STANDARD
                        .decode(data)
                        .expect("base64 of a file part"),
                });
            } else {
                let text = part["value"].as_str().expect("a text part");
                answer.fields.push((name, text.to_owned()));
            }
        }
        answer
    }

    /// `POST` it to `url`. The status and the JSON body of the answer.
    fn post(&self, http: &Client, url: &str) -> Result<(u16, Value), String> {
        let request = if self.files.is_empty() {
            http.post(url).form(&self.fields)
        } else {
            let mut form = multipart::Form::new();
            for (name, value) in &self.fields {
                form = form.text(name.clone(), value.clone());
            }
            for file in &self.files {
                let mut part = multipart::Part::bytes(file.bytes.clone());
                if let Some(name) = &file.file_name {
                    part = part.file_name(name.clone());
                }
                if let Some(kind) = &file.content_type {
                    part = part.mime_str(kind).map_err(|error| error.to_string())?;
                }
                form = form.part(file.name.clone(), part);
            }
            http.post(url).multipart(form)
        };
        let reply = request.send().map_err(|error| error.to_string())?;
        let status = reply.status().as_u16();
        Ok((status, reply.json().unwrap_or(Value::Null)))
    }
}

/// A thread that answers tasks as they appear, so that a test can wait on an MCP client in the
/// meantime. The plan lists the prompts in the order in which the client asks them.
pub struct Answerer {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<Result<Vec<String>, String>>>,
}

impl Answerer {
    fn start(base: String, plan: Vec<(String, Answer)>, within: Duration) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let thread = std::thread::spawn(move || answer_in_turn(&base, &plan, within, &flag));
        Self {
            stop,
            thread: Some(thread),
        }
    }

    /// Wait for the end of the plan. The ids of the tasks that were answered.
    pub fn finish(mut self) -> Vec<String> {
        match self.thread.take().map(JoinHandle::join) {
            Some(Ok(Ok(ids))) => ids,
            Some(Ok(Err(why))) => panic!("the answers failed: {why}"),
            _ => panic!("the thread of the answers ended badly"),
        }
    }

    /// Has the thread ended, with or without an answer for each prompt?
    pub fn is_done(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }
}

impl Drop for Answerer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn answer_in_turn(
    base: &str,
    plan: &[(String, Answer)],
    within: Duration,
    stop: &AtomicBool,
) -> Result<Vec<String>, String> {
    let http = client();
    let mut done = Vec::new();
    for (prompt, answer) in plan {
        let deadline = Instant::now() + within;
        let id = loop {
            if stop.load(Ordering::SeqCst) {
                return Err(format!("stopped before the task {prompt:?} came"));
            }
            if let Some(id) = open_task_with(&http, base, prompt) {
                break id;
            }
            if Instant::now() >= deadline {
                return Err(format!(
                    "no open task with the prompt {prompt:?} in {within:?}"
                ));
            }
            std::thread::sleep(GENTLE_POLL);
        };
        let url = format!("{base}/api/tasks/{id}/submit");
        let (status, body) = answer.post(&http, &url)?;
        if status != 200 || body["success"] != true {
            return Err(format!("the answer to {id} was refused: {status} {body}"));
        }
        done.push(id);
    }
    Ok(done)
}

/// The id of the open task whose prompt is `prompt`, if the Web UI lists one.
fn open_task_with(http: &Client, base: &str, prompt: &str) -> Option<String> {
    let reply = http.get(format!("{base}/api/tasks")).send().ok()?;
    if reply.status() != 200 {
        return None;
    }
    let body: Value = reply.json().ok()?;
    body["tasks"].as_array()?.iter().find_map(|task| {
        let open = task["status"] != "completed";
        (open && task["prompt"] == prompt).then(|| task["task_id"].as_str().map(str::to_owned))?
    })
}

/// A state directory and a port, as one IDE window has them, with the rig on `PATH`.
pub struct Room {
    pub port: u16,
    pub config: PathBuf,
    pub rig: Rig,
    http: Client,
    dir: TempDir,
    story: Story,
}

impl Room {
    /// A room on a port that nothing uses. `id` and `title` name the test in the report.
    pub fn new(id: &'static str, title: &'static str) -> Self {
        Self::on_port(id, title, free_port())
    }

    /// The config says `http_max_retries = 0`: a call must not wait for a retry when the Web UI
    /// cannot take its task. It says `log_level = "INFO"`: a Web UI tells what it does.
    pub fn on_port(id: &'static str, title: &'static str, port: u16) -> Self {
        let dir = tempfile::Builder::new()
            .prefix("aiia-e2e-")
            .tempdir()
            .expect("a state directory");
        for sub in ["home", "tmp"] {
            fs::create_dir_all(dir.path().join(sub)).expect("a subdirectory");
        }
        let layout = Layout::discover().expect("the workspace layout");
        let config = dir.path().join("config.toml");
        let mut overlay = Map::new();
        overlay.insert(
            "web_ui".to_owned(),
            json!({"host": "127.0.0.1", "port": port, "http_max_retries": 0, "log_level": "INFO"}),
        );
        write_config(&config, &layout.config_template(), &overlay).expect("write the config");
        let rig = Rig::new(dir.path());
        Self {
            port,
            config,
            rig,
            http: client(),
            dir,
            story: Story::begin(id, title),
        }
    }

    /// Say why a test cannot run here. The test then returns, and it passes.
    pub fn skip(&mut self, why: &str) {
        eprintln!("skipped: {why}");
        self.story.skipped = Some(why.to_owned());
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    /// The environment of a process in this room. It is built from nothing: the rig is the
    /// `PATH`, and no variable of the test process gets through.
    pub fn env(&self, filter: &str) -> Vec<(&'static str, String)> {
        let sub = |name: &str| self.path().join(name).display().to_string();
        vec![
            ("PATH", self.rig.path().display().to_string()),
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

    /// The binary with the environment of this room, in the directory of this room.
    pub fn command(&self, filter: &str) -> Command {
        let mut command = Command::new(binary());
        command
            .env_clear()
            .envs(self.env(filter))
            .current_dir(self.path());
        command
    }

    /// Change the text of the config file as a person does in an editor. Each pair is a text that
    /// the file holds once, and the text that takes its place. The modification time goes ahead
    /// of the clock, so that the watchers of the processes see a change even when the file
    /// system dates two edits alike. Gives the new text.
    pub fn edit_config(&self, edits: &[(&str, &str)]) -> String {
        let mut text = fs::read_to_string(&self.config).expect("read the config");
        for (old, new) in edits {
            assert_eq!(
                text.matches(old).count(),
                1,
                "the config must hold {old:?} once"
            );
            text = text.replacen(old, new, 1);
        }
        fs::write(&self.config, &text).expect("write the config");
        let file = OpenOptions::new()
            .write(true)
            .open(&self.config)
            .expect("open the config");
        file.set_modified(SystemTime::now() + Duration::from_secs(10))
            .expect("set the modification time");
        text
    }

    /// The snapshot file that the Web UI on `port` keeps beside the config file.
    pub fn snapshot_path(&self, port: u16) -> PathBuf {
        self.path().join(format!("tasks-{port}.json"))
    }

    pub fn snapshot(&self, port: u16) -> Option<Value> {
        serde_json::from_slice(&fs::read(self.snapshot_path(port)).ok()?).ok()
    }

    /// The lock file that serializes the starts of the Web UI on this port.
    pub fn start_lock_path(&self) -> PathBuf {
        self.path()
            .join(format!(".web-ui-start-{}.lock", self.port))
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    /// The status and the text of the answer. `None` when nothing answers.
    pub fn get_text(&self, path: &str) -> Option<(u16, String)> {
        let reply = self.http.get(self.url(path)).send().ok()?;
        let status = reply.status().as_u16();
        Some((status, reply.text().unwrap_or_default()))
    }

    /// The status and the JSON of the answer. `None` when nothing answers.
    pub fn get_json(&self, path: &str) -> Option<(u16, Value)> {
        let reply = self.http.get(self.url(path)).send().ok()?;
        let status = reply.status().as_u16();
        Some((status, reply.json().unwrap_or(Value::Null)))
    }

    pub fn post_json(&self, path: &str, body: &Value) -> Option<(u16, Value)> {
        let reply = self.http.post(self.url(path)).json(body).send().ok()?;
        let status = reply.status().as_u16();
        Some((status, reply.json().unwrap_or(Value::Null)))
    }

    /// What `/api/health` answers when it answers 200 for this server.
    pub fn health(&self) -> Option<Value> {
        let (status, body) = self.get_json("/api/health")?;
        (status == 200 && body["status"] == "ok").then_some(body)
    }

    pub fn wait_for_web_ui(&self, within: Duration) -> Value {
        until(
            within,
            || format!("no Web UI answered on port {}\n{}", self.port, self.logs()),
            || self.health(),
        )
    }

    pub fn wait_for_silence(&self, within: Duration) {
        until(
            within,
            || {
                format!(
                    "a Web UI still listens on port {}\n{}",
                    self.port,
                    self.logs()
                )
            },
            || (!port_open(self.port)).then_some(()),
        );
    }

    /// The tasks that the Web UI lists. `None` when it does not answer.
    pub fn tasks(&self) -> Option<Vec<Value>> {
        let (status, body) = self.get_json("/api/tasks")?;
        (status == 200).then(|| body["tasks"].as_array().cloned().unwrap_or_default())
    }

    pub fn open_task(&self, prompt: &str) -> Option<Value> {
        self.tasks()?
            .into_iter()
            .find(|task| task["prompt"] == prompt && task["status"] != "completed")
    }

    pub fn wait_for_task(&self, prompt: &str, within: Duration) -> Value {
        until_every(
            GENTLE_POLL,
            within,
            || format!("no open task with the prompt {prompt:?}\n{}", self.logs()),
            || self.open_task(prompt),
        )
    }

    /// `POST /api/tasks`, as a script of a user does it. The countdown is off.
    pub fn create_task(&self, task_id: &str, prompt: &str) -> (u16, Value) {
        let body = json!({"task_id": task_id, "prompt": prompt, "auto_resubmit_timeout": 0});
        self.post_json("/api/tasks", &body)
            .unwrap_or_else(|| panic!("the Web UI did not answer\n{}", self.logs()))
    }

    /// `POST /api/tasks/<id>/submit`, as the page does it.
    pub fn answer(&self, task_id: &str, answer: &Answer) -> (u16, Value) {
        let url = self.url(&format!("/api/tasks/{task_id}/submit"));
        answer
            .post(&self.http, &url)
            .unwrap_or_else(|error| panic!("the answer failed: {error}\n{}", self.logs()))
    }

    /// Answer the tasks with these prompts in the background, one after the other.
    pub fn answer_in_background(&self, plan: Vec<(String, Answer)>) -> Answerer {
        Answerer::start(format!("http://127.0.0.1:{}", self.port), plan, LONG)
    }

    /// `route` is `lease` or `lease/release`. What another MCP process would send.
    pub fn lease_call(&self, route: &str, holder: &str) -> Value {
        let (status, body) = self
            .post_json(&format!("/api/{route}"), &json!({"holder": holder}))
            .unwrap_or_else(|| panic!("no answer to {route}\n{}", self.logs()));
        assert_eq!(status, 200, "{route} for {holder}: {body}");
        body
    }

    /// Every log file of the room, for the message of a failed assertion.
    pub fn logs(&self) -> String {
        let mut files: Vec<PathBuf> = Vec::new();
        for dir in [self.path().to_path_buf(), self.path().join("logs")] {
            for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.extension().is_some_and(|extension| extension == "log") {
                    files.push(path);
                }
            }
        }
        files.sort();
        files
            .iter()
            .map(|file| format!("--- {}\n{}\n", file.display(), tail(file, 60)))
            .collect()
    }

    /// The pid that each log of an MCP process names last. These are the Web UIs that may still
    /// run when a test ends in a failure.
    fn last_started_pids(&self) -> Vec<u32> {
        let mut pids = Vec::new();
        for entry in fs::read_dir(self.path()).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|extension| extension == "log")
                && let Some(pid) = started_web_ui_pids(&read_lossy(&path)).pop()
            {
                pids.push(pid);
            }
        }
        pids
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        // The logs of a test that passed are gone with its directory. This is how to read them.
        if std::env::var_os("AIIA_E2E_LOGS").is_some() {
            eprintln!("{}", self.logs());
        }
        // A test that failed halfway leaves the Web UI that its server started. A pid is only
        // sent a signal while the port answers, because a pid of a Web UI that ended long ago
        // may belong to another process by now.
        if port_open(self.port) {
            for pid in self.last_started_pids() {
                send_signal(pid, Signal::KILL);
            }
        }
        if !std::thread::panicking() {
            self.rig.assert_untouched();
        }
    }
}

/// An MCP server process with its pipes. Its log is `<name>.log` in the room.
pub struct Mcp {
    name: String,
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    log: PathBuf,
}

impl Mcp {
    pub fn start(room: &Room, name: &str, filter: &str) -> Self {
        let log = room.path().join(format!("{name}.log"));
        let mut child = room
            .command(filter)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(
                File::create(&log).expect("the log of the server"),
            ))
            .spawn()
            .expect("spawn the server");
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().expect("the output of the server");
        let (sender, lines) = mpsc::channel();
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

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn send(&mut self, messages: &[Value]) {
        let stdin = self.stdin.as_mut().expect("the input is still open");
        for message in messages {
            writeln!(stdin, "{message}").expect("write to the server");
        }
        stdin.flush().expect("flush the input of the server");
    }

    fn opening(&self) -> [Value; 2] {
        [
            json!({
                "jsonrpc": "2.0", "id": 1, "method": "initialize",
                "params": {"protocolVersion": "2025-11-25", "capabilities": {},
                           "clientInfo": {"name": self.name, "version": "1"}},
            }),
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        ]
    }

    fn call(prompt: &str) -> Value {
        json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": {"name": "interactive_feedback", "arguments": {"message": prompt}},
        })
    }

    /// The handshake, and then the wait for the answer to `initialize`.
    pub fn handshake(&mut self) {
        let opening = self.opening();
        self.send(&opening);
        self.response(1, LONG);
    }

    /// One call of the tool with id 2, after the handshake.
    pub fn ask(&mut self, prompt: &str) {
        self.send(&[Self::call(prompt)]);
    }

    /// The handshake and one call of the tool with id 2, sent without waiting for anything.
    pub fn open_and_ask(&mut self, prompt: &str) {
        let [initialize, initialized] = self.opening();
        self.send(&[initialize, initialized, Self::call(prompt)]);
    }

    /// The response with this id. Anything else on the output is passed over.
    pub fn response(&self, id: u64, within: Duration) -> Value {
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

    /// The text of the answer to the call with id 2, after a call that ended without an error.
    pub fn answer_text(&self, within: Duration) -> String {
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
    pub fn end_input(&mut self) {
        drop(self.stdin.take());
    }

    pub fn wait(&mut self, within: Duration) -> ExitStatus {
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
            std::thread::sleep(POLL);
        }
    }

    /// `kill -9`. The process gets no time to give anything back.
    pub fn kill_hard(&mut self) -> ExitStatus {
        self.child.kill().expect("kill the server");
        let status = self.child.wait().expect("wait for the killed server");
        assert_eq!(
            status.signal(),
            Some(9),
            "{}: not killed by SIGKILL",
            self.name
        );
        status
    }

    pub fn log_text(&self) -> String {
        read_lossy(&self.log)
    }

    pub fn count(&self, needle: &str) -> usize {
        self.log_text()
            .lines()
            .filter(|line| line.contains(needle))
            .count()
    }

    /// The Web UIs that this process says it started.
    pub fn started_web_ui_pids(&self) -> Vec<u32> {
        started_web_ui_pids(&self.log_text())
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

/// A Web UI that a test starts by hand, as a person does. Its output is `<label>.log`.
pub struct WebProc {
    child: Child,
    pub port: u16,
    log: PathBuf,
}

impl WebProc {
    pub fn start(room: &Room, label: &str, port: u16, extra: &[&str]) -> Self {
        let log = room.path().join(format!("{label}.log"));
        let file = File::create(&log).expect("the log of the Web UI");
        let child = room
            .command("info")
            .arg("web")
            .args(["--host", "127.0.0.1", "--port", &port.to_string()])
            .args(["--prompt", "", "--predefined-options", ""])
            .args(extra)
            .stdin(Stdio::null())
            .stdout(Stdio::from(file.try_clone().expect("clone the log")))
            .stderr(Stdio::from(file))
            .spawn()
            .expect("start the Web UI");
        Self { child, port, log }
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn log_text(&self) -> String {
        read_lossy(&self.log)
    }

    /// Wait until `/api/health` answers on this port. A process that ends first is a failure.
    pub fn wait_serving(&mut self, room: &Room, within: Duration) {
        let deadline = Instant::now() + within;
        loop {
            if let Some(status) = self.child.try_wait().expect("ask the Web UI") {
                panic!(
                    "the Web UI ended before it served ({status})\n{}",
                    self.log_text()
                );
            }
            if port_open(self.port) {
                let url = format!("http://127.0.0.1:{}/api/health", self.port);
                if let Ok(reply) = room.http.get(url).send()
                    && reply.status() == 200
                {
                    return;
                }
            }
            assert!(
                Instant::now() < deadline,
                "the Web UI did not serve in {within:?}\n{}",
                self.log_text()
            );
            std::thread::sleep(POLL);
        }
    }

    pub fn signal(&self, signal: Signal) {
        send_signal(self.child.id(), signal);
    }

    pub fn wait(&mut self, within: Duration) -> ExitStatus {
        let deadline = Instant::now() + within;
        loop {
            if let Some(status) = self.child.try_wait().expect("wait for the Web UI") {
                return status;
            }
            assert!(
                Instant::now() < deadline,
                "the Web UI did not end in {within:?}\n{}",
                self.log_text()
            );
            std::thread::sleep(POLL);
        }
    }

    pub fn kill_hard(&mut self) -> ExitStatus {
        self.child.kill().expect("kill the Web UI");
        let status = self.child.wait().expect("wait for the killed Web UI");
        assert_eq!(
            status.signal(),
            Some(9),
            "the Web UI was not killed by SIGKILL"
        );
        status
    }
}

impl Drop for WebProc {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
