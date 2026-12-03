//! The MCP binary as a client runs it, for the tests of this group that need a real process.
//!
//! A short version of the helpers of `service_real.rs`, which keeps its own. Each test gives the
//! server a home directory, a temp directory, a configuration and a port of its own. The server
//! logs into a file that the test can read.

use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use aiia_contract::Layout;
use aiia_contract::server::write_config;
use serde_json::{Map, Value, json};
use tempfile::TempDir;

fn binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_ai-intervention-agent"))
}

/// A state directory and a port, as one IDE window would have them.
pub struct Room {
    dir: TempDir,
    config: PathBuf,
    pub port: u16,
}

impl Room {
    pub fn new(port: u16) -> Self {
        let dir = tempfile::Builder::new()
            .prefix("aiia-service-gap-")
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
        Self { dir, config, port }
    }

    pub fn path(&self) -> &Path {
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
}

/// An MCP server process with its pipes.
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
    pub fn open_and_ask(&mut self, prompt: &str) {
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

    /// `kill -s <signal>` at the server. The test code has no `unsafe`, and `kill` is a program
    /// on every system the tests run on.
    pub fn signal(&self, name: &str) {
        let status = Command::new("kill")
            .args(["-s", name, &self.child.id().to_string()])
            .status()
            .expect("kill runs");
        assert!(status.success(), "kill -s {name} failed");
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
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    pub fn log_text(&self) -> String {
        std::fs::read_to_string(&self.log).unwrap_or_default()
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
