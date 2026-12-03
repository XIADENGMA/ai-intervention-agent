//! Locks for the counters and the latency histograms of the tool calls, as the server files them.
//!
//! `tests/test_prom_histogram_r190.py`, class `TestMiddlewareLatencyRecording`. The vector
//! `mcp_metrics` replays `record_call` on the steps that the Python middleware took, so the
//! buckets, the sums and the order of the rows are locked there. It cannot say that the server
//! calls `record_call` with the right status. This file does, with the stdio server over
//! in-memory pipes and a stand-in Web UI.
//!
//! The registry belongs to the process. The tests of this file take turns and start from an
//! empty registry.

mod gap_mcp_support;

use std::sync::Arc;
use std::time::Duration;

use ai_intervention_agent::mcp::local_images::PassThrough;
use ai_intervention_agent::mcp::logring::LogRing;
use ai_intervention_agent::mcp::metrics::{self, Latency, Status};
use ai_intervention_agent::mcp::notifier::NoNotifier;
use ai_intervention_agent::mcp::server::{Assembly, assemble};
use ai_intervention_agent::mcp::web_client::WebClient;
use ai_intervention_agent::mcp::webui::{EnvLookup, WebUiProvider};
use gap_mcp_support::{FakeUi, build, fast, ms};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, Lines};
use tokio::sync::{Mutex, MutexGuard};
use tokio::task::JoinHandle;

const TOOL: &str = "interactive_feedback";

static TURN: Mutex<()> = Mutex::const_new(());

/// A stdio server, a client on its pipes, and the Web UI behind it.
struct Served {
    ui: FakeUi,
    input: DuplexStream,
    lines: Lines<BufReader<DuplexStream>>,
    _serving: JoinHandle<()>,
    _turn: MutexGuard<'static, ()>,
}

async fn serve() -> Served {
    let turn = TURN.lock().await;
    metrics::reset();
    let ui = FakeUi::start().await;
    let built = build(ui.port, fast(), |_| {});
    let env: EnvLookup = Arc::new(|_| None);
    let provider: Arc<dyn WebUiProvider> = built.provider.clone();
    let server = assemble(Assembly {
        config: Arc::clone(&built.config),
        env,
        http: WebClient::new().expect("a client"),
        provider,
        notifier: Arc::new(NoNotifier),
        images: Arc::new(PassThrough),
        ring: LogRing::new(),
        timings: fast(),
    });
    let (input, server_input) = tokio::io::duplex(1 << 20);
    let (server_output, output) = tokio::io::duplex(1 << 20);
    let serving = tokio::spawn(async move {
        server.serve(server_input, server_output).await;
    });
    let mut served = Served {
        ui,
        input,
        lines: BufReader::new(output).lines(),
        _serving: serving,
        _turn: turn,
    };
    served.handshake().await;
    served
}

impl Served {
    async fn send(&mut self, message: Value) {
        self.input
            .write_all(format!("{message}\n").as_bytes())
            .await
            .expect("write");
    }

    async fn read(&mut self) -> Value {
        let line = tokio::time::timeout(Duration::from_secs(10), self.lines.next_line())
            .await
            .expect("the server answers in time")
            .expect("read")
            .expect("a line");
        serde_json::from_str(&line).expect("json")
    }

    /// The next answer. Notifications that come before it are skipped.
    async fn answer(&mut self) -> Value {
        loop {
            let message = self.read().await;
            if message.get("method").is_none() {
                return message;
            }
        }
    }

    async fn handshake(&mut self) {
        self.send(json!({
            "jsonrpc": "2.0", "id": 0, "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "test", "version": "0"},
            },
        }))
        .await;
        let answer = self.answer().await;
        assert_eq!(answer["result"]["protocolVersion"], "2025-06-18");
        self.send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
            .await;
    }

    async fn call(&mut self, id: u64, arguments: Value) {
        self.send(json!({
            "jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": {"name": TOOL, "arguments": arguments},
        }))
        .await;
    }

    /// One call that the user answers.
    async fn answered(&mut self, id: u64, nth: usize) -> Value {
        self.call(
            id,
            json!({"message": "Pick one", "predefined_options": ["A"]}),
        )
        .await;
        let task_id = self.ui.task_id(nth).await;
        self.ui.complete(
            &task_id,
            &json!({"user_input": "done", "selected_options": ["A"]}),
            true,
        );
        self.answer().await
    }
}

fn row(status: Status) -> Option<Latency> {
    metrics::latency_snapshot()
        .into_iter()
        .find(|row| row.tool == TOOL && row.status == status)
}

/// `test_success_path_records_latency`: a call that returns is a success, with one observation.
#[tokio::test]
async fn a_call_that_returns_is_a_success_with_a_latency() {
    let mut served = serve().await;
    let reply = served.answered(1, 0).await;
    assert!(reply.get("result").is_some(), "an answer: {reply}");
    let success = row(Status::Success).expect("a row for the success");
    assert_eq!(success.count, 1);
    assert!(success.sum_seconds > 0.0, "the call took some time");
    assert!(row(Status::Failure).is_none(), "no failure row");
    let stats = metrics::tool_call_stats();
    assert_eq!(stats.len(), 1);
    assert_eq!(
        (stats[0].0.as_str(), stats[0].1.success, stats[0].1.failure),
        (TOOL, 1, 0)
    );
}

/// `test_failure_path_records_latency` and `test_failure_latency_still_increments_count_on_exception`:
/// a call that ends in an error is a failure with one observation, and the error goes on to the
/// client. A call that fails at once lands in the smallest bucket. How the sum follows the
/// duration is locked by the vector `mcp_metrics`, where the clock is scripted.
#[tokio::test]
async fn a_call_that_fails_is_a_failure_with_a_latency_and_the_error_goes_on() {
    let mut served = serve().await;
    served.call(1, json!({"message": "   "})).await;
    let reply = served.answer().await;
    assert!(reply.get("error").is_some(), "an error: {reply}");
    let failure = row(Status::Failure).expect("a row for the failure");
    assert_eq!(failure.count, 1);
    assert!(failure.sum_seconds >= 0.0);
    assert_eq!(
        failure.buckets[0], 1,
        "a call that fails at once is under 0.1 s"
    );
    assert!(row(Status::Success).is_none(), "no success row");
    let stats = metrics::tool_call_stats();
    assert_eq!(
        (stats[0].0.as_str(), stats[0].1.success, stats[0].1.failure),
        (TOOL, 0, 1)
    );
}

/// `test_multiple_calls_accumulate_count_and_sum`.
#[tokio::test]
async fn five_calls_add_up_their_count_and_their_time() {
    let mut served = serve().await;
    for nth in 0..5 {
        let reply = served.answered(nth as u64 + 1, nth).await;
        assert!(reply.get("result").is_some(), "an answer: {reply}");
    }
    let success = row(Status::Success).expect("a row for the successes");
    assert_eq!(success.count, 5);
    assert!(success.sum_seconds > 0.0);
    assert_eq!(metrics::tool_call_stats()[0].1.total, 5);
}

/// The middleware of Python files a call that was cancelled as neither (the `cancel` outcome of the
/// vector `mcp_metrics`). A cancelled call gets no answer, and no row.
#[tokio::test]
async fn a_call_that_is_cancelled_is_neither_a_success_nor_a_failure() {
    let mut served = serve().await;
    served
        .call(
            7,
            json!({"message": "Pick one", "predefined_options": ["A"]}),
        )
        .await;
    served.ui.task_id(0).await;
    served
        .send(json!({
            "jsonrpc": "2.0",
            "method": "notifications/cancelled",
            "params": {"requestId": 7},
        }))
        .await;
    served
        .ui
        .until("the task was closed", |ui| !ui.closed().is_empty())
        .await;
    tokio::time::sleep(ms(200)).await;
    assert!(metrics::tool_call_stats().is_empty(), "no count");
    assert!(metrics::latency_snapshot().is_empty(), "no histogram");
}
