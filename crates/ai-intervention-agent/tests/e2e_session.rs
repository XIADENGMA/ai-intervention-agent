//! The session of criterion 4, with the real binary on both sides.
//!
//! An MCP client starts the binary as the MCP server. It runs `initialize`, `tools/list`,
//! `resources/read` and three calls of `interactive_feedback`. The first call makes the server
//! start the Web UI, which is the Rust one. The test plays the user: it finds each task over HTTP
//! and answers it with text, with options and with an image. The tool list must equal the golden
//! of `mcp_tools_list`, and each result must equal the golden of its `mcp_call_*` scenario.
//!
//! Two clients run the session: `rmcp` and the official Python client. The Python client needs the
//! `mcp` package in `AIIA_ORACLE_PYTHON`. Without it that test prints a note and passes. The
//! binary runs inside the rig in both, so no Python is on its `PATH` (see `e2e_support`).
//!
//! The test of the rig is here too. It proves what the other e2e tests rely on.

#![cfg(unix)]

mod e2e_support;

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use ai_intervention_agent::service::version::own_version;
use aiia_contract::Layout;
use e2e_support::{Answer, INFO, LONG, Room, binary};
use rmcp::model::{CallToolRequestParams, ProtocolVersion, ReadResourceRequestParams};
use rmcp::transport::TokioChildProcess;
use rmcp::{ClientLifecycleMode, ClientServiceExt, ServiceExt};
use serde_json::{Value, json};

const HANDSHAKE_VERSION: &str = "2025-11-25";
/// The era that a client reaches when it asks `server/discover` first and the server answers.
const MODERN_VERSION: &str = "2026-07-28";

/// The three calls of the session: plain text, text with options, and an image. Each is a
/// scenario of `contract/mcp`.
const CALLS: [&str; 3] = [
    "mcp_call_plain",
    "mcp_call_text_and_options",
    "mcp_call_image",
];

/// One call as the oracle recorded it: what the client sends, how the user answers, and what the
/// client gets back.
struct Recorded {
    scenario: &'static str,
    arguments: Value,
    answer: Answer,
    result: Value,
}

impl Recorded {
    fn prompt(&self) -> String {
        self.arguments["message"]
            .as_str()
            .expect("the call has a message")
            .to_owned()
    }
}

fn read_json(path: &Path) -> Value {
    let text =
        fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn recorded_calls(layout: &Layout) -> Vec<Recorded> {
    CALLS
        .iter()
        .map(|&scenario| {
            let steps = read_json(&layout.mcp_dir().join(format!("{scenario}.json")));
            let steps = steps["steps"].as_array().expect("the steps").clone();
            let step = |id: &str| {
                steps
                    .iter()
                    .find(|step| step["id"] == id)
                    .unwrap_or_else(|| panic!("{scenario} has no step {id}"))
            };
            let golden = read_json(&layout.mcp_golden_path(scenario));
            let result = golden["exchanges"]
                .as_array()
                .and_then(|all| all.iter().find(|exchange| exchange["step"] == "result"))
                .and_then(|exchange| exchange["replies"].as_array()?.last())
                .map(|reply| reply["result"].clone())
                .unwrap_or_else(|| panic!("the golden of {scenario} has no result"));
            Recorded {
                scenario,
                arguments: step("call")["message"]["params"]["arguments"].clone(),
                answer: Answer::from_step(step("answer")),
                result,
            }
        })
        .collect()
}

/// The one tool of the tool list in the golden of the oracle.
fn recorded_tool(layout: &Layout) -> Value {
    let golden = read_json(&layout.mcp_golden_path("mcp_tools_list"));
    golden["exchanges"][0]["replies"][0]["result"]["tools"][0].clone()
}

/// What a client saw, in the form of the protocol. Each client fills it in its own way.
struct Seen {
    protocol: String,
    server_name: String,
    server_version: String,
    instructions: String,
    tools: Vec<Value>,
    resource_before: Value,
    resource_after: Value,
    results: Vec<Value>,
}

fn server_info(resource: &Value) -> Value {
    let contents = resource["contents"].as_array().expect("contents");
    assert_eq!(contents.len(), 1, "{resource}");
    assert_eq!(contents[0]["uri"], "aiia://server/info");
    assert_eq!(contents[0]["mimeType"], "application/json");
    serde_json::from_str(contents[0]["text"].as_str().expect("text")).expect("info is JSON")
}

/// The result of a call in the form of the handshake era. The 2026-07-28 era adds `resultType` and
/// the server description under `_meta` to every result. They must be there, and nothing else
/// differs from the golden that the handshake era recorded.
fn without_the_era(result: &Value, protocol: &str, logs: &str) -> Value {
    if protocol != MODERN_VERSION {
        return result.clone();
    }
    let mut result = result.clone();
    let object = result.as_object_mut().expect("a result is an object");
    assert_eq!(
        object.remove("resultType"),
        Some(json!("complete")),
        "the result of the new era says that it is complete\n{logs}"
    );
    let meta = object
        .remove("_meta")
        .expect("the new era describes the server in _meta");
    assert!(
        meta.get("io.modelcontextprotocol/serverInfo").is_some(),
        "{meta}\n{logs}"
    );
    result
}

fn check_session(room: &Room, seen: &Seen, protocol: &str, tool: &Value, calls: &[Recorded]) {
    let logs = || room.logs();
    assert_eq!(seen.protocol, protocol, "{}", logs());
    assert_eq!(seen.server_name, "AI Intervention Agent MCP");
    assert_eq!(seen.server_version, own_version());
    assert!(
        seen.instructions.contains("interactive_feedback"),
        "the instructions name the tool: {}",
        seen.instructions
    );
    assert_eq!(
        seen.tools,
        vec![tool.clone()],
        "the tool list differs from the golden of the oracle"
    );

    // The Web UI is not there until the first call asks for it, and it is there after.
    let before = server_info(&seen.resource_before);
    assert_eq!(before["name"], "AI Intervention Agent MCP");
    assert_eq!(before["transport"], "stdio");
    assert_eq!(before["web_ui"]["running"], false, "{before}");
    let after = server_info(&seen.resource_after);
    assert_eq!(after["web_ui"]["running"], true, "{after}\n{}", logs());
    assert_eq!(after["web_ui"]["port"], room.port);

    assert_eq!(seen.results.len(), calls.len(), "{}", logs());
    for (call, result) in calls.iter().zip(&seen.results) {
        assert_eq!(
            &without_the_era(result, protocol, &logs()),
            &call.result,
            "the result of {}\n{}",
            call.scenario,
            logs()
        );
    }
}

fn answers_for(calls: &[Recorded]) -> Vec<(String, Answer)> {
    calls
        .iter()
        .map(|call| (call.prompt(), call.answer.clone()))
        .collect()
}

async fn rmcp_session(
    room: &Room,
    label: &str,
    calls: &[Recorded],
    lifecycle: Option<ClientLifecycleMode>,
) -> Seen {
    let log =
        File::create(room.path().join(format!("{label}.log"))).expect("the log of the server");
    let command = tokio::process::Command::from(room.command(INFO));
    let (transport, _) = TokioChildProcess::builder(command)
        .stderr(Stdio::from(log))
        .spawn()
        .expect("spawn the server");
    let started = match lifecycle {
        Some(mode) => ().serve_with_lifecycle(transport, mode).await,
        None => ().serve(transport).await,
    };
    let mut client =
        started.unwrap_or_else(|error| panic!("the handshake failed: {error}\n{}", room.logs()));

    let info = serde_json::to_value(client.peer_info().as_deref()).expect("server info as JSON");
    let tools = client.list_tools(None).await.expect("tools/list");
    let uri = || ReadResourceRequestParams::new("aiia://server/info");
    let before = client.read_resource(uri()).await.expect("resources/read");

    let mut results = Vec::new();
    for call in calls {
        let arguments = call
            .arguments
            .as_object()
            .cloned()
            .expect("the arguments are an object");
        let request = CallToolRequestParams::new("interactive_feedback").with_arguments(arguments);
        let result = tokio::time::timeout(LONG * 2, client.call_tool(request))
            .await
            .unwrap_or_else(|_| panic!("{}: no result in time\n{}", call.scenario, room.logs()))
            .unwrap_or_else(|error| {
                panic!(
                    "{}: tools/call failed: {error}\n{}",
                    call.scenario,
                    room.logs()
                )
            });
        results.push(serde_json::to_value(&result).expect("a result as JSON"));
    }
    let after = client.read_resource(uri()).await.expect("resources/read");
    client.close().await.expect("close the session");

    let tools = serde_json::to_value(&tools).expect("tools as JSON");
    Seen {
        protocol: info["protocolVersion"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        server_name: info["serverInfo"]["name"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        server_version: info["serverInfo"]["version"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        instructions: info["instructions"].as_str().unwrap_or_default().to_owned(),
        tools: tools["tools"].as_array().cloned().expect("a tool list"),
        resource_before: serde_json::to_value(&before).expect("a resource as JSON"),
        resource_after: serde_json::to_value(&after).expect("a resource as JSON"),
        results,
    }
}

fn run_rmcp(
    id: &'static str,
    title: &'static str,
    lifecycle: Option<ClientLifecycleMode>,
    protocol: &str,
) {
    let room = Room::new(id, title);
    let layout = Layout::discover().expect("the workspace layout");
    let calls = recorded_calls(&layout);
    let tool = recorded_tool(&layout);
    let answers = room.answer_in_background(answers_for(&calls));

    let runtime = tokio::runtime::Runtime::new().expect("a runtime");
    let seen = runtime.block_on(rmcp_session(&room, "rmcp", &calls, lifecycle));
    let answered = answers.finish();

    assert_eq!(answered.len(), calls.len(), "one task for each call");
    check_session(&room, &seen, protocol, &tool, &calls);
}

#[test]
fn rmcp_client_runs_the_session_against_the_rust_web_ui() {
    run_rmcp(
        "4-rmcp",
        "rmcp client, handshake: list, read, three calls with text, options and an image",
        None,
        HANDSHAKE_VERSION,
    );
}

/// The newest clients try `server/discover` first. The server answers it (the 2026-07-28 era), so
/// the client leaves the handshake out and the session goes on in the new era with the same results.
#[test]
fn rmcp_client_in_auto_mode_runs_the_same_session() {
    let mode = ClientLifecycleMode::Auto {
        preferred_versions: vec![ProtocolVersion::LATEST],
        legacy_version: None,
    };
    run_rmcp(
        "4-rmcp-auto",
        "rmcp client, auto mode: discovers the 2026-07-28 era, same session",
        Some(mode),
        MODERN_VERSION,
    );
}

fn oracle_python(layout: &Layout) -> PathBuf {
    std::env::var_os("AIIA_ORACLE_PYTHON")
        .map(PathBuf::from)
        .unwrap_or_else(|| layout.root.join(".venv/bin/python"))
}

fn python_can_import_the_client(python: &Path) -> bool {
    Command::new(python)
        .args(["-c", "from mcp import Client, StdioServerParameters"])
        .env_clear()
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// One session of the official client, through `tools/golden/mcp_client_session.py`.
fn python_session(
    room: &Room,
    layout: &Layout,
    python: &Path,
    mode: &str,
    calls: &[Recorded],
) -> Seen {
    let env: serde_json::Map<String, Value> = room
        .env(INFO)
        .into_iter()
        .map(|(name, value)| (name.to_owned(), Value::String(value)))
        .collect();
    let spec = json!({
        "command": binary().display().to_string(),
        "args": [],
        "env": env,
        "cwd": room.path().display().to_string(),
        "mode": mode,
        "calls": calls.iter().map(|call| call.arguments.clone()).collect::<Vec<_>>(),
        "call_seconds": LONG.as_secs() * 2,
        "total_seconds": LONG.as_secs() * 4,
    });
    let spec_file = room.path().join(format!("python-{mode}.json"));
    fs::write(&spec_file, spec.to_string()).expect("write the spec");

    let script = layout.root.join("tools/golden/mcp_client_session.py");
    let output = Command::new(python)
        .arg(&script)
        .arg(&spec_file)
        .env_clear()
        .env("PATH", room.rig.path())
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .expect("run the Python client");
    assert!(
        output.status.success(),
        "the Python client failed ({}):\n{}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr),
        room.logs()
    );
    let report: Value = serde_json::from_slice(&output.stdout).expect("the report is JSON");
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    Seen {
        protocol: text(&report["protocol_version"]),
        server_name: text(&report["server_info"]["name"]),
        server_version: text(&report["server_info"]["version"]),
        instructions: text(&report["instructions"]),
        tools: report["tools"].as_array().cloned().expect("a tool list"),
        resource_before: report["resource"].clone(),
        resource_after: report["resource_after"].clone(),
        results: report["calls"].as_array().cloned().expect("the results"),
    }
}

fn run_python(id: &'static str, title: &'static str, mode: &str, protocol: &str) {
    let mut room = Room::new(id, title);
    let layout = Layout::discover().expect("the workspace layout");
    let python = oracle_python(&layout);
    if !python_can_import_the_client(&python) {
        room.skip(&format!("{} has no `mcp` client package", python.display()));
        return;
    }
    let calls = recorded_calls(&layout);
    let tool = recorded_tool(&layout);
    let answers = room.answer_in_background(answers_for(&calls));

    let seen = python_session(&room, &layout, &python, mode, &calls);
    let answered = answers.finish();

    assert_eq!(answered.len(), calls.len(), "one task for each call");
    check_session(&room, &seen, protocol, &tool, &calls);
}

#[test]
fn python_client_runs_the_session_against_the_rust_web_ui() {
    run_python(
        "4-python",
        "Python client, handshake: list, read, three calls with text, options and an image",
        "legacy",
        HANDSHAKE_VERSION,
    );
}

#[test]
fn python_client_in_auto_mode_runs_the_same_session() {
    run_python(
        "4-python-auto",
        "Python client, auto mode: discovers the 2026-07-28 era, same session",
        "auto",
        MODERN_VERSION,
    );
}

/// Run a script in a shell that has the environment of a process of the room. `sh` is named by
/// its path, so it does not need `PATH`. A fake that is run a moment after it was written can meet
/// `ETXTBSY` when another test forks in between. The script is run again then.
fn in_the_room(room: &Room, script: &str) -> String {
    for _ in 0..20 {
        room.rig.forget_calls();
        let output = Command::new("/bin/sh")
            .args(["-c", script])
            .env_clear()
            .envs(room.env(INFO))
            .current_dir(room.path())
            .output()
            .expect("run a shell");
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        if !String::from_utf8_lossy(&output.stderr).contains("Text file busy") {
            return text;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("the fakes of the rig stayed busy");
}

#[test]
fn the_rig_is_the_whole_world_of_a_process_and_it_notices_a_python_call() {
    let room = Room::new(
        "rig",
        "the rig: fake python and python3, nothing else on PATH or in the environment",
    );
    let script = r#"
python -V; echo "python:$?"
python3 -c pass; echo "python3:$?"
command -v ls >/dev/null 2>&1 || echo "ls:absent"
echo "path:$PATH"
export -p
"#;
    let text = in_the_room(&room, script);
    assert!(text.contains("python:127"), "{text}");
    assert!(text.contains("python3:127"), "{text}");
    assert!(
        text.contains("ls:absent"),
        "no other tool is on PATH: {text}"
    );
    assert!(
        text.contains(&format!("path:{}\n", room.rig.path().display())),
        "PATH is the rig and nothing else: {text}"
    );
    for name in ["PYTHONPATH", "VIRTUAL_ENV", "PYTHONHOME", "CONDA_PREFIX"] {
        assert!(!text.contains(name), "{name} reached the process: {text}");
    }
    let calls = room.rig.python_calls();
    assert_eq!(
        calls.lines().collect::<Vec<_>>(),
        ["python -V", "python3 -c pass"]
    );

    // The rig fails the test that it belongs to when a call stays in the file.
    let noticed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        room.rig.assert_untouched();
    }));
    assert!(noticed.is_err(), "a call of Python went unnoticed");
    room.rig.forget_calls();
}
