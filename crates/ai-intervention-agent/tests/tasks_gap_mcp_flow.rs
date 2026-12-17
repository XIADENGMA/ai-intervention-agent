//! `interactive_feedback` when the answer to the posted task is lost, and what the log says about a
//! question that nobody answered.
//!
//! The Web UI may have made the task before the answer to `POST /api/tasks` was lost. The agent
//! asks again, so the task that stays would be a ghost that a person can answer. Each test lets the
//! Web UI take the task, loses the answer, and looks at what the Web UI is told next.
//!
//! Locks `tests/test_post_without_answer_leaves_no_task_r847.py` (all of it but the test of the
//! source structure), `tests/test_normal_outcomes_are_not_errors_r935.py::
//! test_a_question_nobody_answered_in_time_is_info_not_an_error`,
//! `tests/test_task_timeout_explicit_guard_r702.py::TestMcpPayloadOmitsConfigTimeout` and
//! `tests/test_feat_loop_engineering_p1.py::TestMcpToolSurface::test_payload_passthrough_source`
//! and `tests/test_feat_mining3_header_chip.py::TestMCPSchema::test_header_label_in_post_payload`.
//! The other case of each of those classes, `test_tool_signature_has_loop_params` and
//! `test_header_label_in_signature`, is held by the tool list in
//! `contract/mcp/golden/mcp_modern_discover.json`.

mod fake_web_ui;
mod tasks_gap_support;

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::mcp::feedback::{
    CallContext, CallPeer, Cancel, FeedbackParts, FeedbackService, Timings,
};
use ai_intervention_agent::mcp::local_images::PassThrough;
use ai_intervention_agent::mcp::notifier::{NewTask, NewTaskNotifier};
use ai_intervention_agent::mcp::response::ContentBlock;
use ai_intervention_agent::mcp::web_client::{Target, WebClient};
use ai_intervention_agent::mcp::webui::{AttachOnly, EnvLookup, WebUiError, WebUiProvider};
use fake_web_ui::MockWebUi;
use futures_util::future::BoxFuture;
use serde_json::{Map, Value, json};
use tasks_gap_support::{capture_logs, lines_about};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tracing::Level;

fn ms(value: u64) -> Duration {
    Duration::from_millis(value)
}

fn timings(post: Duration) -> Timings {
    Timings {
        poll_fast: ms(20),
        poll_safety_net: ms(30),
        keepalive: Duration::from_secs(20),
        fetch_retry_backoff: vec![0.0, 0.01],
        backend_min: 1,
        backend_buffer: 0,
        shutdown_close_budget: ms(1500),
        client_roots: Duration::from_secs(3),
        local_images: Duration::from_secs(20),
        post,
        post_with_images: post,
    }
}

fn text(content: &[ContentBlock]) -> String {
    match content {
        [ContentBlock::Text(text)] => text.clone(),
        other => panic!("expected one text block, got {other:?}"),
    }
}

struct QuietPeer;

impl CallPeer for QuietPeer {
    fn log_info(&self, _message: &str, _extra: Map<String, Value>) {}

    fn progress(&self, _progress: f64, _message: &str) {}

    fn client_roots(&self) -> BoxFuture<'_, Vec<std::path::PathBuf>> {
        Box::pin(async { Vec::new() })
    }
}

struct QuietNotifier;

impl NewTaskNotifier for QuietNotifier {
    fn new_task(&self, _task: &NewTask<'_>) {}

    fn retract(&self, _task_id: &str, _timeout: Option<Duration>) {}

    fn wait_for_retractions(&self, _timeout: Duration) -> bool {
        true
    }
}

/// A provider that never looks at the Web UI first: the post goes to the port of the config,
/// whatever listens there. `AttachOnly` asks `/api/health` and would stop the call earlier.
struct WithoutHealthCheck(AttachOnly);

impl WebUiProvider for WithoutHealthCheck {
    fn target(&self) -> Result<Target, WebUiError> {
        self.0.target()
    }

    fn ensure_running(&self) -> BoxFuture<'_, Result<Target, WebUiError>> {
        Box::pin(async move { self.0.target() })
    }

    fn release_lease(&self) -> BoxFuture<'_, Option<Value>> {
        self.0.release_lease()
    }
}

fn service_on(port: u16, post: Duration, health_check: bool) -> Arc<FeedbackService> {
    let mut config = Config::default();
    config.web_ui.port = i64::from(port);
    config.web_ui.http_max_retries = 0;
    config.network_security.bind_interface = "127.0.0.1".to_owned();
    let config = Arc::new(ConfigHandle::new(config));
    let env: EnvLookup = Arc::new(|_| None);
    let http = WebClient::new().expect("client");
    let attach = AttachOnly::new(config.clone(), env.clone(), http.clone()).expect("provider");
    let provider: Arc<dyn WebUiProvider> = if health_check {
        Arc::new(attach)
    } else {
        Arc::new(WithoutHealthCheck(attach))
    };
    FeedbackService::new(FeedbackParts {
        provider,
        http,
        config,
        env,
        notifier: Arc::new(QuietNotifier),
        images: Arc::new(PassThrough),
        timings: timings(post),
    })
}

fn context() -> CallContext {
    CallContext {
        peer: Arc::new(QuietPeer),
        cancel: Cancel::never(),
    }
}

async fn ask(service: &Arc<FeedbackService>) -> Vec<ContentBlock> {
    ask_with(service, json!({"message": "r847 question"})).await
}

async fn ask_with(service: &Arc<FeedbackService>, arguments: Value) -> Vec<ContentBlock> {
    let arguments = arguments.as_object().cloned().unwrap_or_default();
    service
        .interactive_feedback(&arguments, &context())
        .await
        .expect("a content")
}

fn resubmit_prompt() -> String {
    Config::default().feedback.resubmit_prompt
}

fn tasks_of(web: &MockWebUi) -> Vec<String> {
    let mut ids: Vec<String> = web
        .shared
        .tasks
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .keys()
        .cloned()
        .collect();
    ids.sort();
    ids
}

fn put_task(web: &MockWebUi, task_id: &str) {
    web.shared
        .tasks
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(
            task_id.to_owned(),
            json!({"task_id": task_id, "status": "active", "prompt": "someone else's question"}),
        );
}

/// A Web UI that hangs up on `POST /api/tasks` after it read the request, like a server that took
/// the task and died before the answer. Every other route answers.
struct HangsUp {
    port: u16,
    seen: Arc<Mutex<Vec<String>>>,
    server: JoinHandle<()>,
}

impl HangsUp {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("address").port();
        let seen: Arc<Mutex<Vec<String>>> = Arc::default();
        let log = Arc::clone(&seen);
        let server = tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let log = Arc::clone(&log);
                tokio::spawn(async move {
                    let mut head = vec![0u8; 8192];
                    let Ok(read) = stream.read(&mut head).await else {
                        return;
                    };
                    let request = String::from_utf8_lossy(&head[..read]).into_owned();
                    let line = request.lines().next().unwrap_or_default().to_owned();
                    log.lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push(line.clone());
                    if line.starts_with("POST /api/tasks ") {
                        return;
                    }
                    let body = if line.contains("/api/health") {
                        json!({"status": "ok", "version": env!("CARGO_PKG_VERSION")})
                    } else {
                        json!({"status": "ok", "success": true, "leases": 1})
                    }
                    .to_string();
                    let reply = format!(
                        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(reply.as_bytes()).await;
                });
            }
        });
        Self { port, seen, server }
    }

    fn requests(&self) -> Vec<String> {
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|line| line.contains("/api/tasks"))
            .cloned()
            .collect()
    }
}

impl Drop for HangsUp {
    fn drop(&mut self) {
        self.server.abort();
    }
}

/// Locks `TestAnAnswerThatNeverArrived` of r847: `test_the_task_the_web_ui_created_is_closed`
/// for the kinds `read-timeout` and `write-timeout` (the client has one timeout for both),
/// `test_it_is_the_close_route_that_does_it` and `test_only_the_task_of_this_call_is_closed`.
#[tokio::test]
async fn a_post_that_times_out_after_the_web_ui_took_the_task_closes_that_task() {
    let web = MockWebUi::start().await;
    web.delay_post_reply(Duration::from_secs(3));
    put_task(&web, "bystander");
    let service = service_on(web.port, ms(200), true);

    let content = ask(&service).await;

    assert_eq!(text(&content), resubmit_prompt());
    let posted = web.posted();
    assert_eq!(posted.len(), 1);
    let task_id = posted[0]["task_id"].as_str().expect("a task id");
    assert_eq!(
        web.closed(),
        [task_id],
        "the close names the task of this call"
    );
    assert!(
        tasks_of(&web).contains(&"bystander".to_owned()),
        "a task of another call is left alone"
    );
    assert!(service.inflight().is_empty());
}

/// Locks `test_the_task_the_web_ui_created_is_closed` of r847 for the kinds `remote-protocol` and
/// `read-error`: the Web UI hangs up and does not answer.
#[tokio::test]
async fn a_post_that_the_web_ui_hangs_up_on_closes_the_task_too() {
    let web = HangsUp::start().await;
    let service = service_on(web.port, Duration::from_secs(5), true);

    let content = ask(&service).await;

    assert_eq!(text(&content), resubmit_prompt());
    let requests = web.requests();
    assert_eq!(requests.len(), 2, "{requests:?}");
    assert!(
        requests[0].starts_with("POST /api/tasks HTTP/1.1"),
        "{requests:?}"
    );
    assert!(
        requests[1].starts_with("POST /api/tasks/") && requests[1].contains("/close HTTP/1.1"),
        "{requests:?}"
    );
}

/// Locks `TestAnAnswerThatCouldNotHaveBeenAboutATask::test_a_refused_connection_still_gives_the_resubmit_prompt`
/// of r847.
#[tokio::test]
async fn a_refused_connection_still_gives_the_resubmit_prompt() {
    let closed_port = {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        listener.local_addr().expect("address").port()
    };
    let service = service_on(closed_port, Duration::from_secs(5), false);

    let content = ask(&service).await;

    assert_eq!(text(&content), resubmit_prompt());
    assert!(
        service.inflight().is_empty(),
        "nothing reached the Web UI, so no task is left to close"
    );
}

/// Locks `TestAnAnswerThatCouldNotHaveBeenAboutATask::test_a_task_the_web_ui_took_and_answered_is_not_closed`
/// of r847.
#[tokio::test]
async fn a_task_the_web_ui_took_and_answered_is_not_closed() {
    let web = MockWebUi::start().await;
    let service = service_on(web.port, Duration::from_secs(5), true);
    let call = {
        let service = Arc::clone(&service);
        tokio::spawn(async move { ask(&service).await })
    };
    let task_id = web.first_task_id().await;
    web.complete(
        &task_id,
        &json!({"user_input": "ok", "selected_options": []}),
        false,
    );

    let content = call.await.expect("join");

    assert!(text(&content).contains("ok"), "{}", text(&content));
    assert!(web.closed().is_empty());
    assert_eq!(tasks_of(&web), [task_id]);
}

/// Locks `TestTheCleanupIsBestEffort::test_a_close_that_fails_does_not_change_the_answer_to_the_agent`
/// of r847.
#[tokio::test]
async fn a_close_that_fails_does_not_change_the_answer_to_the_agent() {
    let web = MockWebUi::start().await;
    web.delay_post_reply(Duration::from_secs(10));
    // The close waits longer than the two seconds that the call gives it.
    web.delay_close_reply(Duration::from_secs(10));
    let service = service_on(web.port, ms(200), true);

    let content = ask(&service).await;

    assert_eq!(text(&content), resubmit_prompt());
    assert_eq!(web.closed().len(), 1, "the close was sent");
}

/// Locks `TestMcpPayloadOmitsConfigTimeout::test_payload_has_no_auto_resubmit_timeout` of r702.
/// The Python test searches the source of the call for the key. The wire shows it: a number in the
/// body of the post would mark the task as one with its own countdown, and a later change of the
/// config would not reach it.
#[tokio::test]
async fn the_post_names_no_countdown_so_the_task_follows_the_config() {
    let web = MockWebUi::start().await;
    web.delay_post_reply(Duration::from_secs(3));
    let service = service_on(web.port, ms(200), true);

    ask(&service).await;

    let posted = web.posted();
    assert_eq!(posted.len(), 1);
    assert!(
        posted[0].get("auto_resubmit_timeout").is_none(),
        "{}",
        posted[0]
    );
}

/// Locks `TestMcpToolSurface::test_payload_passthrough_source` of p1 and
/// `TestMCPSchema::test_header_label_in_post_payload` of mining3. The Python tests search the
/// source of the call for `"loop_id": loop_id`, the four fields after it and the header label. The
/// wire shows that each field of the call is in the body of the post, under its own name, with its
/// own value.
#[tokio::test]
async fn the_loop_fields_and_the_header_label_are_in_the_post() {
    let fields = [
        ("header_label", "Review"),
        ("loop_id", "refactor-auth"),
        ("loop_objective", "Move the session code to the new library"),
        ("loop_phase", "verify"),
        ("success_criteria", "The integration tests are green"),
        ("iteration_label", "2/5"),
    ];
    let mut arguments = Map::new();
    arguments.insert("message".to_owned(), json!("p1 question"));
    for (name, value) in fields {
        arguments.insert(name.to_owned(), json!(value));
    }
    let web = MockWebUi::start().await;
    web.delay_post_reply(Duration::from_secs(3));
    let service = service_on(web.port, ms(200), true);

    ask_with(&service, Value::Object(arguments)).await;

    let posted = web.posted();
    assert_eq!(posted.len(), 1);
    for (name, value) in fields {
        assert_eq!(posted[0][name], json!(value), "{name}");
    }
}

/// Locks `test_a_question_nobody_answered_in_time_is_info_not_an_error` of r935.
#[tokio::test]
async fn a_question_nobody_answered_in_time_is_info_not_an_error() {
    capture_logs();
    let web = MockWebUi::start().await;
    let service = service_on(web.port, Duration::from_secs(5), true);
    put_task(&web, "t-r935");

    let result = service
        .wait_for_task_completion("t-r935", 1, &context())
        .await
        .expect("a result");

    assert_eq!(result, json!({"text": resubmit_prompt()}));
    let lines = lines_about("t-r935");
    let errors: Vec<_> = lines
        .iter()
        .filter(|(level, _)| *level == Level::ERROR)
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
    let unanswered: Vec<_> = lines
        .iter()
        .filter(|(level, message)| *level == Level::INFO && message.contains("没有得到回答"))
        .collect();
    assert_eq!(unanswered.len(), 1, "{lines:?}");
}
