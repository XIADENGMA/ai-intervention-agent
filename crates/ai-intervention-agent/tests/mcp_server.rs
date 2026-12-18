//! The stdio server over in-memory pipes, against a scripted Web UI.

mod fake_web_ui;

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::env::MapEnv;
use ai_intervention_agent::config::model::PROMPT_SUFFIX_DEFAULT;
use ai_intervention_agent::config::paths::{PathContext, Platform};
use ai_intervention_agent::config::timers::ManualTimers;
use ai_intervention_agent::config::watcher::{DEFAULT_INTERVAL, Pace};
use ai_intervention_agent::config::{Config, ConfigHandle, ConfigManager};
use ai_intervention_agent::mcp::feedback::Timings;
use ai_intervention_agent::mcp::live_config::LiveConfig;
use ai_intervention_agent::mcp::local_images::PassThrough;
use ai_intervention_agent::mcp::logring::LogRing;
use ai_intervention_agent::mcp::metrics::{self, ToolStats};
use ai_intervention_agent::mcp::notifier::NoNotifier;
use ai_intervention_agent::mcp::protocol;
use ai_intervention_agent::mcp::rpc::Server;
use ai_intervention_agent::mcp::server::{Assembly, assemble, serve_stdio};
use ai_intervention_agent::mcp::web_client::WebClient;
use ai_intervention_agent::mcp::webui::{AttachOnly, EnvLookup};
use fake_web_ui::MockWebUi;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, Lines};
use tokio::task::JoinHandle;
use tracing::Level;

fn ms(value: u64) -> Duration {
    Duration::from_millis(value)
}

fn fast() -> Timings {
    Timings {
        poll_fast: ms(20),
        poll_safety_net: ms(30),
        keepalive: ms(30),
        fetch_retry_backoff: vec![0.0, 0.01],
        backend_min: 1,
        backend_buffer: 0,
        shutdown_close_budget: ms(1500),
        client_roots: Duration::from_secs(3),
        local_images: Duration::from_secs(20),
        post: Duration::from_secs(5),
        post_with_images: Duration::from_secs(15),
    }
}

struct Rig {
    web: MockWebUi,
    ring: Arc<LogRing>,
    client: Client,
    serving: JoinHandle<()>,
}

struct Client {
    writer: Option<DuplexStream>,
    lines: Lines<BufReader<DuplexStream>>,
}

impl Client {
    async fn send(&mut self, message: Value) {
        let writer = self.writer.as_mut().expect("the input is open");
        writer
            .write_all(format!("{message}\n").as_bytes())
            .await
            .expect("write");
    }

    async fn send_raw(&mut self, text: &str) {
        let writer = self.writer.as_mut().expect("the input is open");
        writer.write_all(text.as_bytes()).await.expect("write");
    }

    async fn read(&mut self) -> Value {
        let line = tokio::time::timeout(Duration::from_secs(10), self.lines.next_line())
            .await
            .expect("the server answers in time")
            .expect("read")
            .expect("a line");
        serde_json::from_str(&line).expect("json")
    }

    /// The next message, or `None` when nothing comes within `wait`.
    async fn read_within(&mut self, wait: Duration) -> Option<Value> {
        let line = tokio::time::timeout(wait, self.lines.next_line())
            .await
            .ok()?
            .expect("read")?;
        Some(serde_json::from_str(&line).expect("json"))
    }

    /// The answer to a request. Notifications that arrive before it are skipped.
    async fn answer(&mut self) -> Value {
        loop {
            let message = self.read().await;
            if message.get("method").is_none() {
                return message;
            }
        }
    }

    async fn request(&mut self, id: Value, method: &str, params: Option<Value>) -> Value {
        let mut message = json!({"jsonrpc": "2.0", "id": id, "method": method});
        if let Some(params) = params {
            message["params"] = params;
        }
        self.send(message).await;
        self.answer().await
    }

    async fn initialize(&mut self, version: &str) -> Value {
        self.request(
            json!(0),
            "initialize",
            Some(json!({
                "protocolVersion": version,
                "capabilities": {},
                "clientInfo": {"name": "test", "version": "0"},
            })),
        )
        .await
    }

    async fn handshake(&mut self) {
        let answer = self.initialize("2025-06-18").await;
        assert_eq!(answer["result"]["protocolVersion"], "2025-06-18");
        self.send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
            .await;
    }

    fn close_input(&mut self) {
        self.writer = None;
    }
}

async fn rig() -> Rig {
    let web = MockWebUi::start().await;
    let mut config = Config::default();
    config.web_ui.port = i64::from(web.port);
    config.web_ui.http_max_retries = 0;
    config.network_security.bind_interface = "127.0.0.1".to_owned();
    let config = Arc::new(ConfigHandle::new(config));
    let env: EnvLookup = Arc::new(|_| None);
    let http = WebClient::new().expect("client");
    let provider = Arc::new(
        AttachOnly::new(Arc::clone(&config), Arc::clone(&env), http.clone()).expect("provider"),
    );
    let ring = LogRing::new();
    let server: Arc<Server> = assemble(Assembly {
        config,
        env,
        http,
        provider,
        notifier: Arc::new(NoNotifier),
        images: Arc::new(PassThrough),
        ring: Arc::clone(&ring),
        timings: fast(),
    });
    let (to_server, server_input) = tokio::io::duplex(1 << 20);
    let (server_output, from_server) = tokio::io::duplex(1 << 20);
    let serving = tokio::spawn(async move {
        server.serve(server_input, server_output).await;
    });
    Rig {
        web,
        ring,
        client: Client {
            writer: Some(to_server),
            lines: BufReader::new(from_server).lines(),
        },
        serving,
    }
}

fn tool_call(id: u64, arguments: &Value, token: Option<Value>) -> Value {
    let mut params = json!({"name": "interactive_feedback", "arguments": arguments});
    if let Some(token) = token {
        params["_meta"] = json!({"progressToken": token});
    }
    json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": params})
}

#[tokio::test]
async fn initialize_agrees_on_a_known_version_and_offers_the_newest_otherwise() {
    let mut rig = rig().await;
    for (asked, answered) in [
        ("2024-11-05", "2024-11-05"),
        ("2025-03-26", "2025-03-26"),
        ("2025-06-18", "2025-06-18"),
        ("2025-11-25", "2025-11-25"),
        ("1999-01-01", "2025-11-25"),
        ("", "2025-11-25"),
    ] {
        let answer = rig.client.initialize(asked).await;
        assert_eq!(answer["id"], 0);
        assert_eq!(answer["result"]["protocolVersion"], answered);
    }
    let answer = rig.client.initialize("2025-06-18").await;
    assert_eq!(
        answer["result"]["serverInfo"]["name"],
        "AI Intervention Agent MCP"
    );
    assert_eq!(
        answer["result"]["capabilities"],
        json!({
            "logging": {},
            "prompts": {"listChanged": true},
            "resources": {"subscribe": false, "listChanged": true},
            "tools": {"listChanged": true},
        })
    );
}

#[tokio::test]
async fn a_bad_initialize_names_every_missing_field() {
    let mut rig = rig().await;
    let answer = rig
        .client
        .request(json!(1), "initialize", Some(json!({})))
        .await;
    assert_eq!(answer["error"]["code"], -32602);
    let message = answer["error"]["message"].as_str().expect("text");
    assert!(message.starts_with("Invalid params: 3 validation errors for InitializeRequest\n"));
    for field in [
        "params.capabilities",
        "params.clientInfo",
        "params.protocolVersion",
    ] {
        assert!(message.contains(field), "{field}");
    }
}

#[tokio::test]
async fn before_initialize_only_ping_is_answered() {
    let mut rig = rig().await;
    let answer = rig.client.request(json!(1), "ping", None).await;
    assert_eq!(answer, json!({"jsonrpc": "2.0", "id": 1, "result": {}}));
    let answer = rig.client.request(json!(2), "tools/list", None).await;
    assert_eq!(
        answer,
        json!({"jsonrpc": "2.0", "id": 2, "error": {
            "code": -32602, "message": "Invalid request parameters", "data": ""
        }})
    );
}

#[tokio::test]
async fn before_initialize_the_sdk_checks_the_parameters_and_the_method_first() {
    let mut rig = rig().await;
    let unknown = rig.client.request(json!(1), "nope/nope", None).await;
    assert_eq!(
        unknown["error"],
        json!({"code": -32601, "message": "Method not found", "data": "nope/nope"})
    );
    let unhandled = rig
        .client
        .request(
            json!(2),
            "resources/subscribe",
            Some(json!({"uri": "aiia://server/info"})),
        )
        .await;
    assert_eq!(unhandled["error"]["code"], -32601);
    let invalid = rig.client.request(json!(3), "resources/read", None).await;
    assert!(invalid["error"]["message"].as_str().is_some_and(|text| {
        text.starts_with("Invalid params: 1 validation error for ReadResourceRequest\nparams\n")
    }));
    let gated = rig
        .client
        .request(json!(4), "prompts/get", Some(json!({"name": "x"})))
        .await;
    assert_eq!(gated["error"]["message"], "Invalid request parameters");

    rig.client.handshake().await;
    let info = read_info(&mut rig.client, 5).await;
    assert_eq!(
        info["error_stats"],
        json!({
            "MCPError:nope/nope": 1,
            "MCPError:resources/subscribe": 1,
            "ValidationError:resources/read": 1,
            "MCPError:prompts/get": 1,
        })
    );
}

#[tokio::test]
async fn a_request_after_initialize_does_not_wait_for_the_initialized_notification() {
    let mut rig = rig().await;
    rig.client.initialize("2025-06-18").await;
    let answer = rig.client.request(json!(5), "tools/list", None).await;
    assert_eq!(answer["id"], 5);
    assert_eq!(answer["result"]["tools"][0]["name"], "interactive_feedback");
}

#[tokio::test]
async fn a_failed_initialize_leaves_the_gate_closed_and_a_bare_initialized_opens_it() {
    let mut rig = rig().await;
    let failed = rig
        .client
        .request(json!(1), "initialize", Some(json!({})))
        .await;
    assert_eq!(failed["error"]["code"], -32602);
    let gated = rig.client.request(json!(2), "tools/list", None).await;
    assert_eq!(gated["error"]["message"], "Invalid request parameters");

    rig.client
        .send(json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized",
            "params": {"_meta": 5},
        }))
        .await;
    let still_gated = rig.client.request(json!(3), "tools/list", None).await;
    assert_eq!(
        still_gated["error"]["message"],
        "Invalid request parameters"
    );

    rig.client
        .send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
        .await;
    let open = rig.client.request(json!(4), "tools/list", None).await;
    assert_eq!(open["result"]["tools"][0]["name"], "interactive_feedback");
}

#[tokio::test]
async fn a_ping_checks_its_meta_like_any_other_request() {
    let mut rig = rig().await;
    rig.client.handshake().await;
    let bad = rig
        .client
        .request(json!(1), "ping", Some(json!({"_meta": 5})))
        .await;
    assert!(bad["error"]["message"].as_str().is_some_and(|text| {
        text.starts_with("Invalid params: 1 validation error for PingRequest\n")
    }));
    let fine = rig
        .client
        .request(json!(2), "ping", Some(json!({"x": 1})))
        .await;
    assert_eq!(fine["result"], json!({}));
}

#[tokio::test]
async fn the_listings_hold_the_captured_entries() {
    let mut rig = rig().await;
    rig.client.handshake().await;
    let tools = rig.client.request(json!(1), "tools/list", None).await;
    assert_eq!(tools["result"], json!({"tools": [protocol::tool_entry()]}));
    let resources = rig.client.request(json!("r"), "resources/list", None).await;
    assert_eq!(resources["id"], "r");
    assert_eq!(
        resources["result"],
        json!({"resources": [protocol::resource_entry()]})
    );
    let templates = rig
        .client
        .request(json!(3), "resources/templates/list", None)
        .await;
    assert_eq!(templates["result"], json!({"resourceTemplates": []}));
    let prompts = rig.client.request(json!(4), "prompts/list", None).await;
    assert_eq!(prompts["result"], json!({"prompts": []}));
    let paged = rig
        .client
        .request(json!(5), "tools/list", Some(json!({"cursor": 5})))
        .await;
    assert!(paged["error"]["message"].as_str().is_some_and(|text| {
        text.starts_with("Invalid params: 1 validation error for ListToolsRequest\nparams.cursor\n")
    }));
}

#[tokio::test]
async fn lines_that_are_no_requests_are_dropped_without_an_answer() {
    let mut rig = rig().await;
    rig.client.handshake().await;
    rig.client.send_raw("\n").await;
    rig.client.send_raw("not json\n").await;
    rig.client.send_raw("[1, 2]\n").await;
    rig.client
        .send(json!({"jsonrpc": "1.0", "id": 1, "method": "ping"}))
        .await;
    rig.client
        .send(json!({"jsonrpc": "2.0", "id": 1.5, "method": "ping"}))
        .await;
    rig.client
        .send(json!({"jsonrpc": "2.0", "id": 2, "method": "ping", "params": [1]}))
        .await;
    rig.client
        .send(json!({"jsonrpc": "2.0", "id": 3, "result": {}}))
        .await;
    let answer = rig.client.request(json!(9), "ping", None).await;
    assert_eq!(answer["id"], 9);
}

#[tokio::test]
async fn failures_have_the_codes_and_the_texts_of_the_python_server() {
    let mut rig = rig().await;
    rig.client.handshake().await;

    let unknown_tool = rig
        .client
        .request(
            json!(1),
            "tools/call",
            Some(json!({"name": "nope", "arguments": {}})),
        )
        .await;
    assert_eq!(
        unknown_tool["error"],
        json!({"code": -32001, "message": "Not found: Unknown tool: 'nope'"})
    );

    let unknown_resource = rig
        .client
        .request(json!(2), "resources/read", Some(json!({"uri": "aiia://x"})))
        .await;
    assert_eq!(
        unknown_resource["error"],
        json!({"code": -32002, "message": "Resource not found: Unknown resource: 'aiia://x'"})
    );

    let unknown_prompt = rig
        .client
        .request(json!(3), "prompts/get", Some(json!({"name": "it's"})))
        .await;
    assert_eq!(
        unknown_prompt["error"],
        json!({"code": -32001, "message": "Not found: Unknown prompt: \"it's\""})
    );

    let unknown_method = rig.client.request(json!(4), "nope/nope", None).await;
    assert_eq!(
        unknown_method["error"],
        json!({"code": -32601, "message": "Method not found", "data": "nope/nope"})
    );

    let unhandled = rig
        .client
        .request(
            json!(5),
            "resources/subscribe",
            Some(json!({"uri": "aiia://server/info"})),
        )
        .await;
    assert_eq!(unhandled["error"]["code"], -32601);

    let wrong_type = rig
        .client
        .request(
            json!(6),
            "tools/call",
            Some(json!({"name": "interactive_feedback", "arguments": {"message": 5, "nope": 1}})),
        )
        .await;
    assert_eq!(
        wrong_type["error"]["message"],
        "Invalid params: 2 validation errors for call[interactive_feedback]\nmessage\n  Input should be a valid string [type=string_type, input_value=5, input_type=int]\n    For further information visit https://errors.pydantic.dev/2.14/v/string_type\nnope\n  Unexpected keyword argument [type=unexpected_keyword_argument, input_value=1, input_type=int]\n    For further information visit https://errors.pydantic.dev/2.14/v/unexpected_keyword_argument"
    );

    let blank = rig
        .client
        .request(
            json!(7),
            "tools/call",
            Some(json!({"name": "interactive_feedback", "arguments": {"message": "  "}})),
        )
        .await;
    assert_eq!(blank["error"]["code"], -32602);
    assert!(blank["error"]["message"].as_str().is_some_and(|text| {
        text.starts_with("Invalid params: Invalid argument: message is empty")
    }));

    let missing = rig.client.request(json!(8), "tools/call", None).await;
    assert!(
        missing["error"]["message"]
            .as_str()
            .is_some_and(|text| text.contains(
                "params\n  Field required [type=missing, input_value={'jsonrpc': '2.0', 'id': ... 'method': 'tools/call'}, input_type=dict]"
            ))
    );

    let info = read_info(&mut rig.client, 9).await;
    assert_eq!(
        info["error_stats"],
        json!({
            "NotFoundError:tools/call": 1,
            "NotFoundError:resources/read": 1,
            "NotFoundError:prompts/get": 1,
            "MCPError:nope/nope": 1,
            "MCPError:resources/subscribe": 1,
            "ValidationError:tools/call": 2,
            "ToolError:tools/call": 1,
        })
    );
}

async fn read_info(client: &mut Client, id: u64) -> Value {
    let answer = client
        .request(
            json!(id),
            "resources/read",
            Some(json!({"uri": "aiia://server/info"})),
        )
        .await;
    let content = &answer["result"]["contents"][0];
    assert_eq!(content["uri"], "aiia://server/info");
    assert_eq!(content["mimeType"], "application/json");
    serde_json::from_str(content["text"].as_str().expect("text")).expect("the text is JSON")
}

#[tokio::test]
async fn the_twenty_first_request_of_a_burst_is_refused() {
    let mut rig = rig().await;
    rig.client.handshake().await;
    for id in 1..=30 {
        rig.client
            .send(json!({"jsonrpc": "2.0", "id": id, "method": "ping"}))
            .await;
    }
    let mut refused = Vec::new();
    for _ in 0..30 {
        let answer = rig.client.read().await;
        if answer.get("error").is_some() {
            refused.push(answer);
        }
    }
    // The handshake took one token and the bucket refills while the lines are read.
    assert!(
        (3..=11).contains(&refused.len()),
        "{} refused",
        refused.len()
    );
    assert_eq!(
        refused[0]["error"],
        json!({"code": -32000, "message": "Rate limit exceeded for client: global"})
    );
}

/// The limiter runs before the counter in the Python chain, so a call that it refused leaves no
/// trace in the metrics. The registry belongs to the process, so a tool name of its own keeps the
/// other tests of this file out of the count.
#[tokio::test]
async fn a_request_the_limiter_refused_is_not_counted_as_a_call() {
    let mut rig = rig().await;
    rig.client.handshake().await;
    for id in 1..=30 {
        rig.client
            .send(json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "tools/call",
                "params": {"name": "order_probe_tool", "arguments": {}},
            }))
            .await;
    }
    let (mut unknown, mut refused) = (0u64, 0u64);
    for _ in 0..30 {
        match rig.client.read().await["error"]["code"].as_i64() {
            Some(-32001) => unknown += 1,
            Some(-32000) => refused += 1,
            other => panic!("unexpected answer {other:?}"),
        }
    }
    assert!(refused > 0, "the burst was not refused");
    let counted = metrics::tool_call_stats()
        .into_iter()
        .find(|(tool, _)| tool == "order_probe_tool")
        .map(|(_, stats)| stats)
        .expect("the calls that passed were counted");
    assert_eq!(
        counted,
        ToolStats {
            success: 0,
            failure: unknown,
            total: unknown,
        }
    );
}

#[tokio::test]
async fn a_call_returns_the_answer_as_text_content_and_reports_its_progress() {
    let mut rig = rig().await;
    rig.client.handshake().await;
    rig.client
        .send(tool_call(
            7,
            &json!({"message": "Pick one", "predefined_options": ["A", "B"]}),
            Some(json!("tok")),
        ))
        .await;
    let task_id = rig.web.first_task_id().await;

    let mut seen_progress = None;
    let mut logs = Vec::new();
    for _ in 0..200 {
        let Some(message) = rig.client.read_within(ms(50)).await else {
            if seen_progress.is_some() && !logs.is_empty() {
                break;
            }
            continue;
        };
        match message["method"].as_str() {
            Some("notifications/progress") => seen_progress = Some(message),
            Some("notifications/message") => logs.push(message),
            other => panic!("unexpected message {other:?}: {message}"),
        }
        if seen_progress.is_some() && !logs.is_empty() {
            break;
        }
    }
    let progress = seen_progress.expect("a progress notification");
    assert_eq!(progress["params"]["progressToken"], "tok");
    assert!(
        progress["params"]["message"]
            .as_str()
            .is_some_and(|text| text.starts_with("Waiting for human feedback ("))
    );
    let created = logs
        .iter()
        .find(|log| {
            log["params"]["data"]["msg"] == format!("Created interactive feedback task {task_id}")
        })
        .expect("the log of the new task");
    assert_eq!(created["params"]["level"], "info");
    assert_eq!(created["params"]["data"]["extra"]["task_id"], task_id);

    rig.web.complete(
        &task_id,
        &json!({"user_input": "hello", "selected_options": ["A"], "images": []}),
        true,
    );
    let answer = rig.client.answer().await;
    assert_eq!(answer["id"], 7);
    assert_eq!(
        answer["result"],
        json!({
            "content": [{
                "text": format!("选择的选项:\n- A\n\n用户输入: hello{PROMPT_SUFFIX_DEFAULT}"),
                "type": "text",
            }],
            "isError": false,
        })
    );
}

#[tokio::test]
async fn progress_needs_a_token_and_logs_follow_the_level_that_the_client_set() {
    let mut rig = rig().await;
    rig.client.handshake().await;
    let level = rig
        .client
        .request(
            json!(1),
            "logging/setLevel",
            Some(json!({"level": "warning"})),
        )
        .await;
    assert_eq!(level["result"], json!({}));
    rig.client
        .send(tool_call(2, &json!({"message": "quiet"}), None))
        .await;
    let task_id = rig.web.first_task_id().await;
    assert!(rig.client.read_within(ms(300)).await.is_none());
    rig.web
        .complete(&task_id, &json!({"user_input": "ok", "images": []}), true);
    let answer = rig.client.read().await;
    assert_eq!(answer["id"], 2);
    assert_eq!(answer["result"]["isError"], false);

    let bad = rig
        .client
        .request(json!(3), "logging/setLevel", Some(json!({"level": "loud"})))
        .await;
    assert!(bad["error"]["message"].as_str().is_some_and(|text| {
        text.contains("[type=literal_error, input_value='loud', input_type=str]")
    }));
}

#[tokio::test]
async fn a_cancelled_call_gets_no_answer_and_its_task_is_closed() {
    let mut rig = rig().await;
    rig.client.handshake().await;
    rig.client
        .send(tool_call(11, &json!({"message": "wait"}), None))
        .await;
    let task_id = rig.web.first_task_id().await;
    rig.client
        .send(json!({
            "jsonrpc": "2.0",
            "method": "notifications/cancelled",
            "params": {"requestId": 11, "reason": "user"},
        }))
        .await;
    for _ in 0..200 {
        if rig.web.closed().contains(&task_id) {
            break;
        }
        tokio::time::sleep(ms(10)).await;
    }
    assert!(rig.web.closed().contains(&task_id));
    let answer = rig.client.request(json!(12), "ping", None).await;
    assert_eq!(answer["id"], 12);
}

fn modern_envelope() -> Value {
    json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientInfo": {"name": "test", "version": "1"},
        "io.modelcontextprotocol/clientCapabilities": {},
    })
}

fn cancel_of(id: u64) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "notifications/cancelled",
        "params": {"requestId": id, "reason": "user"},
    })
}

/// The messages with an id that are left on the output once the server has stopped.
async fn answers_after_the_end(rig: &mut Rig) -> Vec<Value> {
    rig.client.close_input();
    tokio::time::timeout(Duration::from_secs(10), &mut rig.serving)
        .await
        .expect("the server stops")
        .expect("join");
    let mut left = Vec::new();
    while let Some(message) = rig.client.read_within(ms(200)).await {
        if message.get("id").is_some() {
            left.push(message);
        }
    }
    left
}

// The three lines go out in one write. The loop has read the cancel before the task of the call
// can run, so only a call that is in the table when the loop moves on is found by the cancel.
// A call that the cancel missed would be answered as "Connection closed" at the end.
#[tokio::test]
async fn a_cancel_in_the_next_line_finds_the_call_of_the_handshake_era() {
    let mut rig = rig().await;
    rig.client.handshake().await;
    let call = tool_call(11, &json!({"message": "wait"}), None);
    let ping = json!({"jsonrpc": "2.0", "id": 12, "method": "ping"});
    let lines = format!("{call}\n{}\n{ping}\n", cancel_of(11));
    rig.client.send_raw(&lines).await;
    assert_eq!(rig.client.answer().await["id"], 12);
    assert_eq!(answers_after_the_end(&mut rig).await, Vec::<Value>::new());
}

#[tokio::test]
async fn a_cancel_in_the_next_line_finds_the_call_of_the_modern_era() {
    let mut rig = rig().await;
    let mut call = tool_call(11, &json!({"message": "wait"}), None);
    call["params"]["_meta"] = modern_envelope();
    let list = json!({
        "jsonrpc": "2.0",
        "id": 12,
        "method": "tools/list",
        "params": {"_meta": modern_envelope()},
    });
    let lines = format!("{call}\n{}\n{list}\n", cancel_of(11));
    rig.client.send_raw(&lines).await;
    assert_eq!(rig.client.answer().await["id"], 12);
    assert_eq!(answers_after_the_end(&mut rig).await, Vec::<Value>::new());
}

#[tokio::test]
async fn the_end_of_the_input_answers_a_running_call_and_closes_its_task() {
    let mut rig = rig().await;
    rig.client.handshake().await;
    rig.client
        .send(tool_call(21, &json!({"message": "wait"}), None))
        .await;
    let task_id = rig.web.first_task_id().await;
    rig.client.close_input();
    let answer = rig.client.answer().await;
    assert_eq!(
        answer,
        json!({"jsonrpc": "2.0", "id": 21, "error": {"code": -32000, "message": "Connection closed"}})
    );
    tokio::time::timeout(Duration::from_secs(10), &mut rig.serving)
        .await
        .expect("the server stops")
        .expect("join");
    assert!(rig.web.closed().contains(&task_id));
}

#[tokio::test]
async fn the_info_resource_reports_the_state_of_both_processes() {
    let mut rig = rig().await;
    rig.client.handshake().await;
    rig.ring
        .push(&Level::WARN, "ai_intervention_agent.server", "boot");
    rig.web.set_logs(vec![
        json!({"ts_unix": 1, "level_no": 30, "level_name": "WARNING", "logger_name": "web", "message": "old"}),
        json!({"ts_unix": 9_999_999_999_i64, "level_no": 40, "level_name": "ERROR", "logger_name": "web", "message": "new"}),
        json!("not an entry"),
    ]);
    rig.client
        .send(tool_call(1, &json!({"message": "hold"}), None))
        .await;
    let task_id = rig.web.first_task_id().await;

    let info = read_info(&mut rig.client, 2).await;
    let keys: Vec<&str> = info
        .as_object()
        .expect("object")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        [
            "name",
            "version",
            "transport",
            "error_stats",
            "build",
            "runtime",
            "process",
            "fastmcp",
            "middleware",
            "web_ui",
            "task_queue",
            "interactive_feedback",
            "sse_bus",
            "recent_logs"
        ]
    );
    assert_eq!(info["name"], "AI Intervention Agent MCP");
    assert_eq!(info["transport"], "stdio");
    assert_eq!(info["error_stats"], json!({}));
    assert_eq!(info["middleware"][0], "ErrorHandlingMiddleware");
    assert_eq!(
        info["web_ui"],
        json!({"host": "127.0.0.1", "port": rig.web.port, "running": true})
    );
    assert_eq!(
        info["task_queue"],
        json!({"held_by": "web_ui", "total": 1, "pending": 0, "active": 1})
    );
    assert_eq!(
        info["interactive_feedback"],
        json!({"created_total": 1, "completed_total": 0, "failed_total": 0})
    );
    let sse_keys: Vec<&str> = info["sse_bus"]
        .as_object()
        .expect("object")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        sse_keys,
        [
            "emit_total",
            "latest_event_id",
            "gap_warnings_emitted",
            "backpressure_discards",
            "subscriber_count",
            "history_size",
            "heartbeat_total",
            "oversize_drops",
            "emit_by_type"
        ]
    );
    let logs = &info["recent_logs"];
    assert_eq!(logs["mcp_count"], 1);
    assert_eq!(logs["web_ui_count"], 2);
    assert_eq!(logs["count"], 3);
    let order: Vec<&str> = logs["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .map(|entry| entry["message"].as_str().expect("message"))
        .collect();
    assert_eq!(order[0], "old");
    assert_eq!(order[2], "new");
    assert_eq!(logs["entries"][1]["source"], "mcp");
    assert_eq!(logs["entries"][0]["source"], "web_ui");

    let again = read_info(&mut rig.client, 3).await;
    assert_eq!(again["sse_bus"]["cached"], true);
    assert_eq!(again["recent_logs"]["web_ui_meta"], json!({"cached": true}));

    rig.web
        .complete(&task_id, &json!({"user_input": "x"}), true);
}

#[tokio::test]
async fn the_info_resource_says_so_when_the_web_ui_is_down_or_unhappy() {
    let mut rig = rig().await;
    rig.client.handshake().await;
    rig.web.answer_system_routes_with(500);
    let sick = read_info(&mut rig.client, 1).await;
    assert_eq!(
        sick["task_queue"],
        json!({"held_by": "web_ui", "probe_error": "HTTP 500"})
    );
    assert_eq!(sick["sse_bus"], json!({"error": "sse-stats HTTP 500"}));
    assert_eq!(
        sick["recent_logs"]["web_ui_meta"],
        json!({"error": "recent-logs HTTP 500"})
    );

    rig.web.stop();
    tokio::time::sleep(ms(100)).await;
    let down = read_info(&mut rig.client, 2).await;
    assert_eq!(down["web_ui"]["running"], false);
    assert_eq!(down["task_queue"], json!({"held_by": "web_ui"}));
    assert_eq!(
        down["sse_bus"],
        json!({"available": false, "reason": "web_ui not running"})
    );
    assert_eq!(
        down["recent_logs"]["web_ui_meta"],
        json!({"available": false, "reason": "web_ui not running"})
    );
}

/// A watcher that runs and never looks twice.
struct Idle;

impl Pace for Idle {
    fn wait(&mut self, _interval: Duration) -> impl Future<Output = ()> + Send {
        std::future::pending()
    }
}

/// `serve_stdio` on a config file in a temp dir. A change of the port waits for its save, which
/// the manual timers never fire, so only a shutdown can write it.
struct LiveServer {
    dir: tempfile::TempDir,
    manager: ConfigManager,
    timers: Arc<ManualTimers>,
    client: Client,
    serving: JoinHandle<i32>,
}

impl LiveServer {
    fn start(stop: impl Future<Output = i32> + Send + 'static) -> Self {
        let dir = tempfile::Builder::new()
            .prefix("aiia-serve-")
            .tempdir()
            .expect("temp dir");
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "[web_ui]\nport = 8765\n").expect("write the config");
        let vars = MapEnv::default();
        let ctx = PathContext {
            platform: Platform::current(),
            env: &vars,
            cwd: std::env::current_dir().ok(),
            exe: std::env::current_exe().ok(),
        };
        let timers = Arc::new(ManualTimers::new());
        let manager = ConfigManager::open_in(
            &path.to_string_lossy(),
            &ctx,
            Arc::new(ManualClock::new(1_800_000_000.0)),
            timers.clone(),
        );
        let config = LiveConfig::with_manager(manager.clone());
        config.watch_with(DEFAULT_INTERVAL, Idle);
        manager
            .set("web_ui.port", json!(9100), true)
            .expect("set the port");

        let env: EnvLookup = Arc::new(|_| None);
        let (to_server, server_input) = tokio::io::duplex(1 << 20);
        let (server_output, from_server) = tokio::io::duplex(1 << 20);
        let serving = tokio::spawn(serve_stdio(
            config,
            env,
            LogRing::new(),
            server_input,
            server_output,
            stop,
        ));
        Self {
            dir,
            manager,
            timers,
            client: Client {
                writer: Some(to_server),
                lines: BufReader::new(from_server).lines(),
            },
            serving,
        }
    }

    fn text(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("config.toml")).expect("read the config")
    }

    /// The exit status, once the server has returned.
    async fn status(&mut self) -> i32 {
        (&mut self.serving).await.expect("the server task")
    }

    /// The state that every way out of the process must leave: the change that waited is in the
    /// file, the timer of that save is called off and the watcher is stopped.
    fn assert_shut_down(&self) {
        assert!(!self.manager.is_file_watcher_running());
        assert!(self.timers.pending_delays().is_empty());
        assert!(self.text().contains("port = 9100"), "{}", self.text());
    }
}

#[tokio::test]
async fn the_end_of_the_input_writes_a_change_that_waits_and_stops_the_watcher() {
    let mut server = LiveServer::start(std::future::pending());
    server.client.handshake().await;
    assert!(server.manager.is_file_watcher_running());
    assert_eq!(server.timers.pending_delays().len(), 1, "the save waits");
    assert!(server.text().contains("port = 8765"), "nothing is written");

    server.client.close_input();
    assert_eq!(server.status().await, 0);
    server.assert_shut_down();
}

#[tokio::test]
async fn a_stop_signal_ends_the_server_with_its_status_and_the_same_shutdown() {
    let (stop, stopped) = tokio::sync::oneshot::channel::<i32>();
    let mut server = LiveServer::start(async move { stopped.await.unwrap_or(1) });
    server.client.handshake().await;
    assert!(server.manager.is_file_watcher_running());

    stop.send(143).expect("the server waits for the signal");
    assert_eq!(server.status().await, 143);
    server.assert_shut_down();
}
