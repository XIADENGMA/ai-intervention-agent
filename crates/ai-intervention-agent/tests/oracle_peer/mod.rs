//! A Python Web UI and a clean state directory, for tests that run the MCP binary the way a
//! client does.
//!
//! The Web UI is the oracle, started through the contract harness. The MCP server gets its own
//! home directory, temp directory and configuration, which point at that Web UI.

// Every test crate compiles this file on its own and uses a part of it.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use aiia_contract::server::write_config;
use aiia_contract::{Layout, Scenario, Server, Target};
use serde_json::{Map, Value, json};
use tempfile::TempDir;

/// What the user types into the Web UI, and what the tool hands back with its suffix.
pub const ANSWER_FORM: &str = "feedback_text=Yes%2C+go.";
pub const TOOL_TEXT: &str = "用户输入: Yes, go.\n请积极调用 interactive_feedback 工具";

pub struct Fixture {
    pub layout: Layout,
    oracle: Target,
    /// Kept alive for the whole test. Dropping it stops the Web UI.
    pub web: Server,
    /// Home directory, temp directory and configuration of the MCP server under test.
    state: TempDir,
    pub config: PathBuf,
}

impl Fixture {
    /// Start the Web UI before any async runtime exists. The starter uses blocking HTTP.
    pub fn start() -> Self {
        let layout = Layout::discover().expect("workspace layout");
        let oracle = layout.oracle().expect("the Python oracle");
        let scenario: Scenario = serde_json::from_value(json!({
            "name": "mcp_oracle_peer",
            "steps": [],
        }))
        .expect("scenario");
        let web = Server::start(&oracle, &scenario, &layout.config_template())
            .expect("start the Web UI of the oracle");

        let state = tempfile::Builder::new()
            .prefix("aiia-oracle-peer-")
            .tempdir()
            .expect("state dir");
        for sub in ["home", "tmp"] {
            std::fs::create_dir_all(state.path().join(sub)).expect("create state subdirectory");
        }
        let config = state.path().join("config.toml");
        let mut overlay = Map::new();
        overlay.insert(
            "web_ui".to_owned(),
            json!({"host": "127.0.0.1", "port": web.port}),
        );
        write_config(&config, &layout.config_template(), &overlay).expect("write config");
        Self {
            layout,
            oracle,
            web,
            state,
            config,
        }
    }

    pub fn binary() -> PathBuf {
        PathBuf::from(env!("CARGO_BIN_EXE_ai-intervention-agent"))
    }

    pub fn state(&self) -> &Path {
        self.state.path()
    }

    /// The environment of a server process: clean, as the contract harness starts it.
    pub fn env(&self) -> Vec<(&'static str, String)> {
        let path = |sub: &str| self.state.path().join(sub).display().to_string();
        vec![
            (
                "PATH",
                std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_owned()),
            ),
            ("HOME", path("home")),
            ("TMPDIR", path("tmp")),
            ("LANG", "en_US.UTF-8".to_owned()),
            ("NO_COLOR", "1".to_owned()),
            (
                "AI_INTERVENTION_AGENT_CONFIG_FILE",
                self.config.display().to_string(),
            ),
        ]
    }

    pub fn server_log(&self) -> PathBuf {
        self.state.path().join("server.log")
    }

    pub fn log_tail(&self) -> String {
        let text = std::fs::read_to_string(self.server_log()).unwrap_or_default();
        let lines: Vec<&str> = text.lines().collect();
        lines[lines.len().saturating_sub(30)..].join("\n")
    }

    pub fn python(&self) -> &Path {
        match &self.oracle {
            Target::Oracle { python, .. } => python,
            Target::Candidate { .. } => unreachable!("the layout builds an oracle target"),
        }
    }

    pub fn oracle_src(&self) -> &Path {
        match &self.oracle {
            Target::Oracle { src, .. } => src,
            Target::Candidate { .. } => unreachable!("the layout builds an oracle target"),
        }
    }
}

pub fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio runtime")
}

pub fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .build()
        .expect("http client")
}

/// The task with this prompt on the Web UI, if the tool has posted it.
pub async fn find_task(http: &reqwest::Client, base: &str, prompt: &str) -> Option<String> {
    let body: Value = http
        .get(format!("{base}/api/tasks"))
        .send()
        .await
        .expect("list tasks")
        .json()
        .await
        .expect("task list is JSON");
    body["tasks"]
        .as_array()
        .and_then(|tasks| tasks.iter().find(|task| task["prompt"] == prompt))
        .and_then(|task| task["task_id"].as_str())
        .map(str::to_owned)
}

/// Wait until the task with this prompt exists and return its id.
pub async fn wait_for_task(http: &reqwest::Client, base: &str, prompt: &str) -> String {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(id) = find_task(http, base, prompt).await {
            return id;
        }
        assert!(
            Instant::now() < deadline,
            "no task with the prompt {prompt:?} appeared on {base}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Wait for the task, answer it as the user would, and return its id.
pub async fn answer_task(http: &reqwest::Client, base: &str, prompt: &str) -> String {
    let id = wait_for_task(http, base, prompt).await;
    let reply = http
        .post(format!("{base}/api/tasks/{id}/submit"))
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(ANSWER_FORM)
        .send()
        .await
        .expect("submit the answer");
    assert!(reply.status().is_success(), "submit answered {reply:?}");
    id
}
