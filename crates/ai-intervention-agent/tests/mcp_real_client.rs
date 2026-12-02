//! The Rust MCP server against the MCP clients people run.
//!
//! A test client written for this server can share a misreading of the protocol with it. These
//! tests use the `rmcp` client and the official Python client instead. Each one starts the
//! binary, runs `initialize`, `tools/list`, `resources/read` and one `tools/call` of
//! `interactive_feedback`. The Web UI is the Python oracle. The test plays the user: it finds the
//! task over HTTP and answers it.
//!
//! The Python client needs the `mcp` package in the oracle environment. Without it that test
//! prints a note and passes.

use std::path::{Path, PathBuf};
use std::process::{Command as StdCommand, Stdio};
use std::time::{Duration, Instant};

use aiia_contract::server::write_config;
use aiia_contract::{Layout, Scenario, Server, Target};
use rmcp::model::{CallToolRequestParams, ProtocolVersion, ReadResourceRequestParams};
use rmcp::transport::TokioChildProcess;
use rmcp::{ClientLifecycleMode, ClientServiceExt, ServiceExt};
use serde_json::{Map, Value, json};
use tempfile::TempDir;
use tokio::process::Command;

/// What the user types into the Web UI, and what the tool must hand back with its suffix.
const ANSWER_FORM: &str = "feedback_text=Yes%2C+go.";
const TOOL_TEXT: &str = "用户输入: Yes, go.\n请积极调用 interactive_feedback 工具";
const HANDSHAKE_VERSION: &str = "2025-11-25";

struct Fixture {
    layout: Layout,
    oracle: Target,
    /// Kept alive for the whole test. Dropping it stops the Web UI.
    web: Server,
    /// Home directory, temp directory and configuration of the MCP server under test.
    state: TempDir,
    config: PathBuf,
}

impl Fixture {
    /// Start the Web UI before any async runtime exists. The starter uses blocking HTTP.
    fn start() -> Self {
        let layout = Layout::discover().expect("workspace layout");
        let oracle = layout.oracle().expect("the Python oracle");
        let scenario: Scenario = serde_json::from_value(json!({
            "name": "mcp_real_client",
            "steps": [],
        }))
        .expect("scenario");
        let web = Server::start(&oracle, &scenario, &layout.config_template())
            .expect("start the Web UI of the oracle");

        let state = tempfile::Builder::new()
            .prefix("aiia-real-client-")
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

    fn binary() -> PathBuf {
        PathBuf::from(env!("CARGO_BIN_EXE_ai-intervention-agent"))
    }

    /// The environment of a server process: clean, as the contract harness starts it.
    fn env(&self) -> Vec<(&'static str, String)> {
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

    fn server_log(&self) -> PathBuf {
        self.state.path().join("server.log")
    }

    fn log_tail(&self) -> String {
        let text = std::fs::read_to_string(self.server_log()).unwrap_or_default();
        let lines: Vec<&str> = text.lines().collect();
        lines[lines.len().saturating_sub(30)..].join("\n")
    }

    fn python(&self) -> &Path {
        match &self.oracle {
            Target::Oracle { python, .. } => python,
            Target::Candidate { .. } => unreachable!("the layout builds an oracle target"),
        }
    }

    fn oracle_src(&self) -> &Path {
        match &self.oracle {
            Target::Oracle { src, .. } => src,
            Target::Candidate { .. } => unreachable!("the layout builds an oracle target"),
        }
    }
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio runtime")
}

/// Wait until the task with this prompt exists, answer it as the user would, and return its id.
async fn answer_task(http: &reqwest::Client, base: &str, prompt: &str) -> String {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let body: Value = http
            .get(format!("{base}/api/tasks"))
            .send()
            .await
            .expect("list tasks")
            .json()
            .await
            .expect("task list is JSON");
        let found = body["tasks"]
            .as_array()
            .and_then(|tasks| tasks.iter().find(|task| task["prompt"] == prompt));
        if let Some(task) = found {
            let id = task["task_id"].as_str().expect("task id").to_owned();
            let reply = http
                .post(format!("{base}/api/tasks/{id}/submit"))
                .header("Content-Type", "application/x-www-form-urlencoded")
                .body(ANSWER_FORM)
                .send()
                .await
                .expect("submit the answer");
            assert!(reply.status().is_success(), "submit answered {reply:?}");
            return id;
        }
        assert!(
            Instant::now() < deadline,
            "no task with the prompt {prompt:?} appeared on {base}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// One full session of the `rmcp` client. Returns what the client saw, as JSON.
async fn rmcp_session(fixture: &Fixture, lifecycle: Option<ClientLifecycleMode>) -> Value {
    let mut command = Command::new(Fixture::binary());
    command
        .env_clear()
        .envs(fixture.env())
        .current_dir(fixture.state.path());
    let log = std::fs::File::create(fixture.server_log()).expect("server log");
    let (transport, _) = TokioChildProcess::builder(command)
        .stderr(Stdio::from(log))
        .spawn()
        .expect("spawn the server");

    let started = match lifecycle {
        Some(mode) => ().serve_with_lifecycle(transport, mode).await,
        None => ().serve(transport).await,
    };
    let mut client = match started {
        Ok(client) => client,
        Err(err) => panic!("the handshake failed: {err}\n{}", fixture.log_tail()),
    };

    let info = serde_json::to_value(client.peer_info().as_deref()).expect("server info as JSON");
    let tools = client.list_tools(None).await.expect("tools/list");
    let resource = client
        .read_resource(ReadResourceRequestParams::new("aiia://server/info"))
        .await
        .expect("resources/read");

    let prompt = format!("Ship it? (rmcp {})", std::process::id());
    let arguments = json!({"message": prompt})
        .as_object()
        .cloned()
        .expect("object");
    let http = reqwest::Client::builder()
        .no_proxy()
        .build()
        .expect("http client");
    let base = fixture.web.base_url.clone();
    let (call, task_id) = tokio::join!(
        client.call_tool(
            CallToolRequestParams::new("interactive_feedback").with_arguments(arguments)
        ),
        answer_task(&http, &base, &prompt),
    );
    let call = match call {
        Ok(call) => call,
        Err(err) => panic!("tools/call failed: {err}\n{}", fixture.log_tail()),
    };
    client.close().await.expect("close the session");

    json!({
        "peer": info,
        "tools": serde_json::to_value(&tools).expect("tools as JSON"),
        "resource": serde_json::to_value(&resource).expect("resource as JSON"),
        "call": serde_json::to_value(&call).expect("call as JSON"),
        "task_id": task_id,
    })
}

fn check_rmcp_report(report: &Value) {
    assert_eq!(report["peer"]["protocolVersion"], HANDSHAKE_VERSION);
    assert_eq!(
        report["peer"]["serverInfo"]["name"],
        "AI Intervention Agent MCP"
    );
    assert_eq!(report["peer"]["serverInfo"]["version"], "1.9.2");
    assert!(
        report["peer"]["instructions"]
            .as_str()
            .is_some_and(|text| text.contains("interactive_feedback")),
        "the instructions name the tool: {}",
        report["peer"]["instructions"]
    );

    let tools = report["tools"]["tools"].as_array().expect("tool list");
    assert_eq!(tools.len(), 1, "one tool: {tools:?}");
    let tool = &tools[0];
    assert_eq!(tool["name"], "interactive_feedback");
    assert_eq!(
        tool["annotations"]["title"],
        "Interactive Feedback (人机协作反馈)"
    );
    assert_eq!(tool["annotations"]["readOnlyHint"], false);
    assert_eq!(tool["annotations"]["destructiveHint"], false);
    assert_eq!(tool["annotations"]["idempotentHint"], false);
    assert_eq!(tool["annotations"]["openWorldHint"], true);
    assert!(
        tool["inputSchema"]["properties"]["message"].is_object(),
        "the schema describes `message`: {}",
        tool["inputSchema"]
    );

    let contents = report["resource"]["contents"].as_array().expect("contents");
    assert_eq!(contents.len(), 1);
    assert_eq!(contents[0]["uri"], "aiia://server/info");
    assert_eq!(contents[0]["mimeType"], "application/json");
    let info: Value =
        serde_json::from_str(contents[0]["text"].as_str().expect("text")).expect("info is JSON");
    assert_eq!(info["name"], "AI Intervention Agent MCP");
    assert_eq!(info["transport"], "stdio");
    assert_eq!(info["web_ui"]["running"], true);

    assert!(report["task_id"].as_str().is_some_and(|id| !id.is_empty()));
    assert_eq!(report["call"]["isError"], false);
    let blocks = report["call"]["content"]
        .as_array()
        .expect("content blocks");
    assert_eq!(blocks.len(), 1, "one block: {blocks:?}");
    assert_eq!(blocks[0]["type"], "text");
    assert_eq!(blocks[0]["text"], TOOL_TEXT);
}

#[test]
fn rmcp_client_runs_a_feedback_round_trip() {
    let fixture = Fixture::start();
    let report = runtime().block_on(rmcp_session(&fixture, None));
    check_rmcp_report(&report);
}

/// The newest clients try `server/discover` first. This server speaks the handshake only. It
/// answers `-32601`, and the client must fall back to `initialize` and finish the round trip.
#[test]
fn rmcp_client_in_auto_mode_falls_back_to_the_handshake() {
    let fixture = Fixture::start();
    let mode = ClientLifecycleMode::Auto {
        preferred_versions: vec![ProtocolVersion::LATEST],
        legacy_version: None,
    };
    let report = runtime().block_on(rmcp_session(&fixture, Some(mode)));
    check_rmcp_report(&report);
}

/// A client that insists on `server/discover` gets an error and no session. The Python server
/// answers it. The Rust server does not, and `contract/mcp/pending.txt` lists the scenario that
/// pins what the oracle sends.
#[test]
fn rmcp_client_that_insists_on_discovery_is_refused() {
    let fixture = Fixture::start();
    let mut command = Command::new(Fixture::binary());
    command
        .env_clear()
        .envs(fixture.env())
        .current_dir(fixture.state.path());
    let log = std::fs::File::create(fixture.server_log()).expect("server log");
    let outcome = runtime().block_on(async {
        let (transport, _) = TokioChildProcess::builder(command)
            .stderr(Stdio::from(log))
            .spawn()
            .expect("spawn the server");
        let mode = ClientLifecycleMode::Discover {
            preferred_versions: vec![ProtocolVersion::LATEST],
        };
        ().serve_with_lifecycle(transport, mode)
            .await
            .map(|client| client.is_closed())
    });
    assert!(
        outcome.is_err(),
        "the server answered discovery; move the pending scenario to the passing ones"
    );
}

/// The Python client runs through `tools/golden/mcp_client_check.py`.
fn python_can_import_the_client(python: &Path) -> bool {
    StdCommand::new(python)
        .args(["-c", "from mcp import Client, StdioServerParameters"])
        .env_clear()
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn run_python_client(fixture: &Fixture, server: &[String]) -> Value {
    let script = fixture
        .layout
        .serve_script()
        .with_file_name("mcp_client_check.py");
    let output = StdCommand::new(fixture.python())
        .arg(&script)
        .arg(&fixture.web.base_url)
        .arg(fixture.state.path())
        .arg(&fixture.config)
        .args(server)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .expect("run the Python client");
    assert!(
        output.status.success(),
        "the Python client failed ({}):\n{}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr),
        fixture.log_tail()
    );
    serde_json::from_slice(&output.stdout).expect("the report is JSON")
}

/// Both servers answer the same Python client, so the reports match. The one difference is
/// intended: the Python server also speaks the `2026-07-28` protocol, and a client that probes
/// for it gets it, while the Rust server makes the client fall back to the handshake.
#[test]
fn python_client_sees_the_same_server_as_the_python_one() {
    let fixture = Fixture::start();
    if !python_can_import_the_client(fixture.python()) {
        eprintln!(
            "skipped: {} has no `mcp` client package",
            fixture.python().display()
        );
        return;
    }
    let rust = run_python_client(&fixture, &[Fixture::binary().display().to_string()]);
    let oracle = run_python_client(
        &fixture,
        &[
            "/usr/bin/env".to_owned(),
            format!("PYTHONPATH={}", fixture.oracle_src().display()),
            fixture.python().display().to_string(),
            "-m".to_owned(),
            "ai_intervention_agent.server".to_owned(),
        ],
    );

    for mode in ["legacy", "auto"] {
        assert_eq!(
            rust[mode]["protocol_version"], HANDSHAKE_VERSION,
            "the {mode} connection of the Rust server"
        );
        assert_eq!(rust[mode]["is_error"], false);
        assert_eq!(rust[mode]["content"][0]["text"], TOOL_TEXT);

        let mut rust_mode = rust[mode].clone();
        let mut oracle_mode = oracle[mode].clone();
        for report in [&mut rust_mode, &mut oracle_mode] {
            report["protocol_version"] = Value::Null;
        }
        assert_eq!(rust_mode, oracle_mode, "the {mode} report differs");
    }
}
