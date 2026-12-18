//! The Rust MCP server against the MCP clients people run.
//!
//! A test client written for this server can share a misreading of the protocol with it. These
//! tests use the `rmcp` client, which another team wrote. Each one starts the binary, opens a
//! session with `initialize` or with `server/discover`, and runs `tools/list`, `resources/read`
//! and one `tools/call` of `interactive_feedback`. The Web UI is the binary's own. The test plays
//! the user: it finds the task over HTTP and answers it.
//!
//! The server speaks two protocol eras on one pipe, and the first request of a connection picks
//! one. A client that opens with `initialize` gets the handshake era (`2025-11-25`). A client
//! that probes with `server/discover` gets the `2026-07-28` era.

// The roots capability is deprecated in the protocol (SEP-2577). The server still asks for roots
// and clients still answer, so these tests use it.
#![allow(deprecated)]

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use base64::Engine as _;
use rmcp::handler::client::ClientHandler;
use rmcp::model::{
    CallToolRequestParams, ClientCapabilities, ClientConfig, Implementation, ListRootsResult,
    ProtocolVersion, ReadResourceRequestParams, Root,
};
use rmcp::service::RequestContext;
use rmcp::transport::TokioChildProcess;
use rmcp::{ClientLifecycleMode, ClientServiceExt, ErrorData, RoleClient, ServiceExt};
use serde_json::{Value, json};
use tokio::process::Command;

mod web_peer;

use web_peer::{Fixture, answer_task, http_client, runtime, tool_text};

/// The version that a session opened with `initialize` ends on.
const HANDSHAKE_VERSION: &str = "2025-11-25";
/// The version that a session opened with `server/discover` ends on.
const MODERN_VERSION: &str = "2026-07-28";

/// One full session of the `rmcp` client. Returns what the client saw, as JSON.
async fn rmcp_session(fixture: &Fixture, lifecycle: Option<ClientLifecycleMode>) -> Value {
    let mut command = Command::new(Fixture::binary());
    command
        .env_clear()
        .envs(fixture.env())
        .current_dir(fixture.state());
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
    let http = http_client();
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

fn check_rmcp_report(report: &Value, version: &str) {
    assert_eq!(report["peer"]["protocolVersion"], version);
    assert_eq!(
        report["peer"]["serverInfo"]["name"],
        "AI Intervention Agent MCP"
    );
    assert_eq!(
        report["peer"]["serverInfo"]["version"],
        env!("CARGO_PKG_VERSION")
    );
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
    assert_eq!(blocks[0]["text"], tool_text());
}

/// The client opens with `initialize`: the handshake era.
#[test]
fn rmcp_client_runs_a_feedback_round_trip() {
    let fixture = Fixture::start();
    let report = runtime().block_on(rmcp_session(&fixture, None));
    check_rmcp_report(&report, HANDSHAKE_VERSION);
}

/// The newest clients try `server/discover` first. The server answers it, so the client stays in
/// the `2026-07-28` era and finishes the round trip there. It never falls back to `initialize`.
#[test]
fn rmcp_client_in_auto_mode_discovers_the_new_era() {
    let fixture = Fixture::start();
    let mode = ClientLifecycleMode::Auto {
        preferred_versions: vec![ProtocolVersion::LATEST],
        legacy_version: None,
    };
    let report = runtime().block_on(rmcp_session(&fixture, Some(mode)));
    check_rmcp_report(&report, MODERN_VERSION);
}

/// A client that insists on `server/discover` has no fallback. It gets a session now, because the
/// server answers the probe.
#[test]
fn rmcp_client_that_insists_on_discovery_gets_the_new_era() {
    let fixture = Fixture::start();
    let mode = ClientLifecycleMode::Discover {
        preferred_versions: vec![ProtocolVersion::LATEST],
    };
    let report = runtime().block_on(rmcp_session(&fixture, Some(mode)));
    check_rmcp_report(&report, MODERN_VERSION);
}

/// A PNG of one pixel.
const PIXEL: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC";

/// A client of the `rmcp` crate with a roots handler. It names one folder and counts how often
/// the server asks.
struct WorkspaceClient {
    folder: PathBuf,
    asked: Arc<AtomicUsize>,
}

impl ClientHandler for WorkspaceClient {
    fn get_info(&self) -> ClientConfig {
        ClientConfig::new(
            ClientCapabilities::builder()
                .enable_roots()
                .enable_roots_list_changed()
                .build(),
            Implementation::new("aiia-roots-test", "1"),
        )
    }

    async fn list_roots(
        &self,
        _context: RequestContext<RoleClient>,
    ) -> Result<ListRootsResult, ErrorData> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let uri = format!("file://{}", self.folder.display());
        Ok(ListRootsResult::new(vec![
            Root::new(uri).with_name("workspace"),
        ]))
    }
}

/// What the Web UI holds for the task whose prompt has this marker: the whole prompt, and the
/// status and bytes of the first image. The task is answered as well.
async fn serve_marked_task(
    http: &reqwest::Client,
    base: &str,
    marker: &str,
) -> (String, String, u16, Vec<u8>) {
    let id = {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            let list: Value = http
                .get(format!("{base}/api/tasks"))
                .send()
                .await
                .expect("list tasks")
                .json()
                .await
                .expect("task list is JSON");
            let found = list["tasks"].as_array().and_then(|tasks| {
                tasks
                    .iter()
                    .find(|task| task["prompt"].as_str().is_some_and(|p| p.contains(marker)))
                    .and_then(|task| task["task_id"].as_str().map(str::to_owned))
            });
            if let Some(id) = found {
                break id;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "no task with {marker:?}"
            );
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    };
    let task: Value = http
        .get(format!("{base}/api/tasks/{id}"))
        .send()
        .await
        .expect("get the task")
        .json()
        .await
        .expect("task is JSON");
    let prompt = task["task"]["prompt"].as_str().expect("prompt").to_owned();
    let image = http
        .get(format!("{base}/api/tasks/{id}/images/0"))
        .send()
        .await
        .expect("get the image");
    let status = image.status().as_u16();
    let bytes = image.bytes().await.expect("image bytes").to_vec();
    let reply = http
        .post(format!("{base}/api/tasks/{id}/submit"))
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(web_peer::ANSWER_FORM)
        .send()
        .await
        .expect("submit the answer");
    assert!(reply.status().is_success(), "submit answered {reply:?}");
    (id, prompt, status, bytes)
}

/// The `rmcp` client answers `roots/list` with its workspace folder. The server reads the image
/// that the prompt links by a relative path, and the Web UI serves the bytes. Nothing else makes
/// the path resolve. The scenarios `mcp_call_local_images_roots*` hold the refused and absent
/// cases.
#[test]
fn rmcp_client_that_lists_a_root_gets_its_relative_image_read() {
    let fixture = Fixture::start();
    let workspace = fixture.state().join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace folder");
    let pixel = base64::engine::general_purpose::STANDARD
        .decode(PIXEL)
        .expect("a PNG in base64");
    std::fs::write(workspace.join("aiia-rmcp-pic.png"), &pixel).expect("write the image");

    let asked = Arc::new(AtomicUsize::new(0));
    let handler = WorkspaceClient {
        folder: std::fs::canonicalize(&workspace).expect("real path"),
        asked: Arc::clone(&asked),
    };
    let marker = format!("rmcp-roots-{}", std::process::id());
    let prompt = format!("Look {marker}: ![pic](aiia-rmcp-pic.png)");

    let outcome = runtime().block_on(async {
        let mut command = Command::new(Fixture::binary());
        command
            .env_clear()
            .envs(fixture.env())
            .current_dir(fixture.state());
        let log = std::fs::File::create(fixture.server_log()).expect("server log");
        let (transport, _) = TokioChildProcess::builder(command)
            .stderr(Stdio::from(log))
            .spawn()
            .expect("spawn the server");
        let mut client = match handler.serve(transport).await {
            Ok(client) => client,
            Err(err) => panic!("the handshake failed: {err}\n{}", fixture.log_tail()),
        };
        let arguments = json!({"message": prompt})
            .as_object()
            .cloned()
            .expect("object");
        let http = http_client();
        let (call, seen) = tokio::join!(
            client.call_tool(
                CallToolRequestParams::new("interactive_feedback").with_arguments(arguments)
            ),
            serve_marked_task(&http, &fixture.web.base_url, &marker),
        );
        let call = match call {
            Ok(call) => call,
            Err(err) => panic!("tools/call failed: {err}\n{}", fixture.log_tail()),
        };
        client.close().await.expect("close the session");
        (call, seen)
    });
    let (call, (task_id, task_prompt, status, bytes)) = outcome;

    assert_eq!(asked.load(Ordering::SeqCst), 1, "{}", fixture.log_tail());
    assert_eq!(call.is_error, Some(false));
    assert_eq!(
        task_prompt,
        format!("Look {marker}: ![pic](/api/tasks/{task_id}/images/0)")
    );
    assert_eq!(status, 200);
    assert_eq!(bytes, pixel);
}
