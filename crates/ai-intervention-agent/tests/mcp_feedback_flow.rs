//! The `interactive_feedback` flow against a scripted Web UI.

mod fake_web_ui;

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use ai_intervention_agent::config::model::PROMPT_SUFFIX_DEFAULT;
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::mcp::feedback::{
    CallContext, CallPeer, Cancel, FeedbackParts, FeedbackService, Timings, ToolFailure,
};
use ai_intervention_agent::mcp::local_images::PassThrough;
use ai_intervention_agent::mcp::notifier::{NewTask, NewTaskNotifier};
use ai_intervention_agent::mcp::response::ContentBlock;
use ai_intervention_agent::mcp::web_client::{Target, WebClient};
use ai_intervention_agent::mcp::webui::{AttachOnly, EnvLookup, WebUiError, WebUiProvider};
use fake_web_ui::MockWebUi;
use futures_util::future::BoxFuture;
use serde_json::{Map, Value, json};

fn ms(value: u64) -> Duration {
    Duration::from_millis(value)
}

fn fast() -> Timings {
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
        post: Duration::from_secs(5),
        post_with_images: Duration::from_secs(15),
    }
}

fn args(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

fn text(content: &[ContentBlock]) -> String {
    match content {
        [ContentBlock::Text(text)] => text.clone(),
        other => panic!("expected one text block, got {other:?}"),
    }
}

#[derive(Default)]
struct RecordingPeer {
    logs: Mutex<Vec<(String, Map<String, Value>)>>,
    progress: Mutex<Vec<(f64, String)>>,
}

impl CallPeer for RecordingPeer {
    fn log_info(&self, message: &str, extra: Map<String, Value>) {
        self.logs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((message.to_owned(), extra));
    }

    fn progress(&self, progress: f64, message: &str) {
        self.progress
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((progress, message.to_owned()));
    }

    fn client_roots(&self) -> BoxFuture<'_, Vec<std::path::PathBuf>> {
        Box::pin(async { Vec::new() })
    }
}

#[derive(Default)]
struct RecordingNotifier {
    new_tasks: Mutex<Vec<String>>,
    retracted: Mutex<Vec<(String, Option<Duration>)>>,
}

impl NewTaskNotifier for RecordingNotifier {
    fn new_task(&self, task: &NewTask<'_>) {
        self.new_tasks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(format!("{}|{}", task.task_id, task.message));
    }

    fn retract(&self, task_id: &str, timeout: Option<Duration>) {
        self.retracted
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((task_id.to_owned(), timeout));
    }

    fn wait_for_retractions(&self, _timeout: Duration) -> bool {
        true
    }
}

/// Wraps a provider and counts the calls to `ensure_running`.
struct Counting {
    inner: AttachOnly,
    ensured: Mutex<usize>,
    /// The config that the service reads, for a test that edits it while a call waits.
    config: Arc<ConfigHandle>,
}

impl WebUiProvider for Counting {
    fn target(&self) -> Result<Target, WebUiError> {
        self.inner.target()
    }

    fn ensure_running(&self) -> BoxFuture<'_, Result<Target, WebUiError>> {
        *self.ensured.lock().unwrap_or_else(PoisonError::into_inner) += 1;
        self.inner.ensure_running()
    }

    fn release_lease(&self) -> BoxFuture<'_, Option<Value>> {
        self.inner.release_lease()
    }
}

struct Rig {
    web: MockWebUi,
    service: Arc<FeedbackService>,
    provider: Arc<Counting>,
    peer: Arc<RecordingPeer>,
    notifier: Arc<RecordingNotifier>,
}

fn build(
    port: u16,
    timings: Timings,
    configure: impl FnOnce(&mut Config),
) -> (Arc<FeedbackService>, Arc<Counting>, Arc<RecordingNotifier>) {
    let mut config = Config::default();
    config.web_ui.port = i64::from(port);
    config.web_ui.http_max_retries = 0;
    config.network_security.bind_interface = "127.0.0.1".to_owned();
    configure(&mut config);
    let config = Arc::new(ConfigHandle::new(config));
    let env: EnvLookup = Arc::new(|_| None);
    let http = WebClient::new().expect("client");
    let provider = Arc::new(Counting {
        inner: AttachOnly::new(config.clone(), env.clone(), http.clone()).expect("provider"),
        ensured: Mutex::new(0),
        config: config.clone(),
    });
    let notifier = Arc::new(RecordingNotifier::default());
    let service = FeedbackService::new(FeedbackParts {
        provider: provider.clone(),
        http,
        config,
        env,
        notifier: notifier.clone(),
        images: Arc::new(PassThrough),
        timings,
    });
    (service, provider, notifier)
}

async fn rig_with(timings: Timings, configure: impl FnOnce(&mut Config)) -> Rig {
    let web = MockWebUi::start().await;
    let (service, provider, notifier) = build(web.port, timings, configure);
    Rig {
        web,
        service,
        provider,
        peer: Arc::new(RecordingPeer::default()),
        notifier,
    }
}

async fn rig() -> Rig {
    rig_with(fast(), |_| {}).await
}

impl Rig {
    fn ctx(&self) -> CallContext {
        CallContext {
            peer: self.peer.clone(),
            cancel: Cancel::never(),
        }
    }

    fn start_call(
        &self,
        arguments: Value,
    ) -> tokio::task::JoinHandle<Result<Vec<ContentBlock>, ToolFailure>> {
        let service = Arc::clone(&self.service);
        let ctx = self.ctx();
        let arguments = args(arguments);
        tokio::spawn(async move { service.interactive_feedback(&arguments, &ctx).await })
    }

    async fn wait_for_subscriber(&self) {
        for _ in 0..500 {
            if !self
                .web
                .shared
                .subscribers
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .is_empty()
            {
                return;
            }
            tokio::time::sleep(ms(10)).await;
        }
        panic!("the event stream was never opened");
    }

    fn resubmit_prompt(&self) -> String {
        Config::default().feedback.resubmit_prompt
    }

    fn counters(&self) -> Vec<(&'static str, u64)> {
        self.service.counters().snapshot().to_vec()
    }
}

#[tokio::test]
async fn an_answer_on_the_event_stream_ends_the_wait() {
    let mut slow = fast();
    slow.poll_fast = Duration::from_secs(60);
    slow.poll_safety_net = Duration::from_secs(60);
    let rig = rig_with(slow, |_| {}).await;
    let call = rig.start_call(json!({
        "message": "  Pick one  ",
        "predefined_options": ["A", {"label": "B", "default": true}],
        "header_label": "H",
        "loop_id": "loop-1",
    }));
    let task_id = rig.web.first_task_id().await;
    rig.wait_for_subscriber().await;
    rig.web.complete(
        &task_id,
        &json!({"user_input": "hello", "selected_options": ["A"], "images": []}),
        true,
    );
    let content = call.await.expect("join").expect("content");
    assert_eq!(
        text(&content),
        format!("选择的选项:\n- A\n\n用户输入: hello{PROMPT_SUFFIX_DEFAULT}")
    );

    let posted = rig.web.posted();
    assert_eq!(posted.len(), 1);
    let keys: Vec<&str> = posted[0]
        .as_object()
        .expect("object")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        [
            "task_id",
            "prompt",
            "predefined_options",
            "predefined_options_defaults",
            "feedback_placeholder",
            "header_label",
            "loop_id",
            "loop_objective",
            "loop_phase",
            "success_criteria",
            "iteration_label",
        ]
    );
    assert_eq!(posted[0]["prompt"], "Pick one");
    assert_eq!(posted[0]["predefined_options"], json!(["A", "B"]));
    assert_eq!(
        posted[0]["predefined_options_defaults"],
        json!([false, true])
    );
    assert_eq!(posted[0]["header_label"], "H");
    assert_eq!(posted[0]["loop_id"], "loop-1");
    assert_eq!(posted[0]["loop_phase"], Value::Null);
    assert!(
        task_id.contains('-') && task_id.len() > 36,
        "prefix and uuid: {task_id}"
    );

    assert_eq!(
        rig.counters(),
        [
            ("created_total", 1),
            ("completed_total", 1),
            ("failed_total", 0)
        ]
    );
    assert!(rig.service.inflight().is_empty());
    assert_eq!(rig.service.failure_streak().count(), 0);

    let logs = rig.peer.logs.lock().expect("lock").clone();
    let messages: Vec<&str> = logs.iter().map(|(message, _)| message.as_str()).collect();
    assert_eq!(messages.len(), 3, "{messages:?}");
    assert_eq!(
        messages[0],
        format!("Created interactive feedback task {task_id}")
    );
    assert_eq!(
        logs[0].1.keys().collect::<Vec<_>>(),
        ["task_id", "message_len", "options_count"]
    );
    assert_eq!(logs[0].1["message_len"], 8);
    assert_eq!(logs[0].1["options_count"], 2);
    assert_eq!(
        messages[1],
        format!("Waiting for human feedback on task {task_id}")
    );
    assert_eq!(
        logs[1].1.keys().collect::<Vec<_>>(),
        ["task_id", "web_ui_host", "web_ui_port"]
    );
    assert_eq!(logs[1].1["web_ui_host"], "127.0.0.1");
    assert_eq!(logs[1].1["web_ui_port"], rig.web.port);
    assert!(messages[2].starts_with(&format!(
        "Received human feedback for task {task_id} (took "
    )));
    assert_eq!(
        logs[2].1.keys().collect::<Vec<_>>(),
        ["task_id", "duration_ms"]
    );

    let notified = rig.notifier.new_tasks.lock().expect("lock").clone();
    assert_eq!(notified, [format!("{task_id}|Pick one")]);
    let retracted = rig.notifier.retracted.lock().expect("lock").clone();
    assert_eq!(retracted, [(task_id, None)]);
}

#[tokio::test]
async fn polling_finds_the_answer_without_events() {
    let rig = rig().await;
    let call = rig.start_call(json!({"message": "Question"}));
    let task_id = rig.web.first_task_id().await;
    tokio::time::sleep(ms(100)).await;
    rig.web.complete(
        &task_id,
        &json!({"user_input": "polled", "selected_options": [], "images": []}),
        false,
    );
    let content = call.await.expect("join").expect("content");
    assert_eq!(
        text(&content),
        format!("用户输入: polled{PROMPT_SUFFIX_DEFAULT}")
    );
}

#[tokio::test]
async fn with_the_event_stream_up_the_poll_is_only_a_safety_net() {
    let rig = rig_with(
        Timings {
            poll_fast: ms(10),
            poll_safety_net: ms(500),
            ..fast()
        },
        |_| {},
    )
    .await;
    let call = rig.start_call(json!({"message": "Q"}));
    let task_id = rig.web.first_task_id().await;
    rig.wait_for_subscriber().await;
    tokio::time::sleep(ms(100)).await;
    let answered = Instant::now();
    rig.web.complete(
        &task_id,
        &json!({"user_input": "quiet", "selected_options": [], "images": []}),
        false,
    );
    call.await.expect("join").expect("content");
    assert!(
        answered.elapsed() >= ms(150),
        "an answer without an event waits for the safety net: {:?}",
        answered.elapsed()
    );
}

#[tokio::test]
async fn with_the_event_stream_down_the_poll_is_quick() {
    let rig = rig_with(
        Timings {
            poll_fast: ms(20),
            poll_safety_net: Duration::from_secs(30),
            ..fast()
        },
        |_| {},
    )
    .await;
    rig.web.answer_events_with(404);
    let call = rig.start_call(json!({"message": "Q"}));
    let task_id = rig.web.first_task_id().await;
    tokio::time::sleep(ms(100)).await;
    rig.web.complete(
        &task_id,
        &json!({"user_input": "quick", "selected_options": [], "images": []}),
        false,
    );
    let content = tokio::time::timeout(Duration::from_secs(5), call)
        .await
        .expect("answered in time")
        .expect("join")
        .expect("content");
    assert_eq!(
        text(&content),
        format!("用户输入: quick{PROMPT_SUFFIX_DEFAULT}")
    );
}

#[tokio::test]
async fn a_task_the_web_ui_lost_counts_as_an_unanswered_round() {
    let rig = rig().await;
    rig.web.answer_gets_with(404);
    let content = rig
        .start_call(json!({"message": "Question"}))
        .await
        .expect("join")
        .expect("content");
    assert_eq!(text(&content), rig.resubmit_prompt());
    assert_eq!(
        rig.counters(),
        [
            ("created_total", 1),
            ("completed_total", 0),
            ("failed_total", 1)
        ]
    );
    assert_eq!(rig.service.unanswered_streak().count(), 1);
    assert_eq!(rig.service.failure_streak().count(), 0);
    assert!(rig.service.inflight().is_empty());
    assert!(rig.web.closed().is_empty());
}

#[tokio::test]
async fn the_countdown_answer_takes_the_next_resubmit_sentence_each_round() {
    let rig = rig_with(fast(), |config| {
        config.feedback.resubmit_followups = vec!["second".to_owned(), "third".to_owned()];
        config.feedback.resubmit_mode = "escalate".to_owned();
    })
    .await;
    let mut texts = Vec::new();
    for index in 0..3 {
        let call = rig.start_call(json!({"message": "Q"}));
        for _ in 0..500 {
            if rig.web.posted().len() > index {
                break;
            }
            tokio::time::sleep(ms(10)).await;
        }
        let task_id = rig.web.posted()[index]["task_id"]
            .as_str()
            .expect("id")
            .to_owned();
        rig.web.complete(
            &task_id,
            &json!({"user_input": "typed", "selected_options": [], "images": [], "auto_resubmit": true}),
            false,
        );
        texts.push(text(&call.await.expect("join").expect("content")));
    }
    assert_eq!(
        texts,
        [
            format!("用户输入: typed{PROMPT_SUFFIX_DEFAULT}"),
            format!("用户输入: second{PROMPT_SUFFIX_DEFAULT}"),
            format!("用户输入: third{PROMPT_SUFFIX_DEFAULT}"),
        ]
    );
    assert_eq!(rig.service.unanswered_streak().count(), 3);
}

#[tokio::test]
async fn an_edit_of_the_config_while_the_task_waits_counts_for_the_answer() {
    // Python reads the feedback settings when the answer is here, not when the task is posted.
    let rig = rig().await;
    let edit = |key: &str, value: Value| {
        let mut changes = Map::new();
        changes.insert(key.to_owned(), value);
        rig.provider
            .config
            .update("feedback", &changes)
            .expect("the edit is valid");
    };
    let answer = json!({"user_input": "typed", "selected_options": [], "images": [],
                        "auto_resubmit": true});
    let mut texts = Vec::new();
    for (index, (key, value)) in [
        ("prompt_suffix", json!(" [edited suffix]")),
        ("resubmit_followups", json!(["edited second"])),
    ]
    .into_iter()
    .enumerate()
    {
        let call = rig.start_call(json!({"message": "Q"}));
        for _ in 0..500 {
            if rig.web.posted().len() > index {
                break;
            }
            tokio::time::sleep(ms(10)).await;
        }
        let task_id = rig.web.posted()[index]["task_id"]
            .as_str()
            .expect("id")
            .to_owned();
        edit(key, value);
        rig.web.complete(&task_id, &answer, false);
        texts.push(text(&call.await.expect("join").expect("content")));
    }
    assert_eq!(
        texts,
        [
            "用户输入: typed [edited suffix]",
            "用户输入: edited second [edited suffix]",
        ]
    );
}

#[tokio::test]
async fn a_typed_answer_clears_the_unanswered_rounds() {
    let rig = rig().await;
    rig.service.unanswered_streak().hit();
    let call = rig.start_call(json!({"message": "Q"}));
    let task_id = rig.web.first_task_id().await;
    rig.web.complete(
        &task_id,
        &json!({"user_input": "yes", "selected_options": [], "images": []}),
        false,
    );
    call.await.expect("join").expect("content");
    assert_eq!(rig.service.unanswered_streak().count(), 0);
}

#[tokio::test]
async fn a_refused_task_gives_the_resubmit_sentence_then_the_reason() {
    let rig = rig().await;
    rig.web
        .reply_to_post(400, json!({"error": "prompt   is\nbad"}));
    for round in 1..=3 {
        let content = rig
            .start_call(json!({"message": "Q"}))
            .await
            .expect("join")
            .expect("content");
        let shown = text(&content);
        if round < 3 {
            assert_eq!(shown, rig.resubmit_prompt());
        } else {
            assert!(shown.starts_with("【interactive_feedback 暂时不可用】已连续 3 次调用失败"));
            assert!(
                shown.contains("原因：Web UI 拒绝了新任务（HTTP 400：prompt is bad）\n"),
                "{shown}"
            );
        }
    }
    assert_eq!(
        rig.counters(),
        [
            ("created_total", 3),
            ("completed_total", 0),
            ("failed_total", 3)
        ]
    );
    assert!(
        rig.service.inflight().is_empty(),
        "a 4xx leaves no task behind"
    );
}

#[tokio::test]
async fn the_token_wall_hint_follows_a_401() {
    let rig = rig().await;
    rig.web.reply_to_post(401, json!({"error": "unauthorized"}));
    for _ in 0..3 {
        let _ = rig.start_call(json!({"message": "Q"})).await;
    }
    let content = rig
        .start_call(json!({"message": "Q"}))
        .await
        .expect("join")
        .expect("content");
    assert!(
        text(&content).contains(
            "（HTTP 401：unauthorized）。Web UI 开着令牌墙，这个 MCP 服务没有被放行。请检查 network_security.api_token，设好后约 2 秒生效。"
        ),
        "{}",
        text(&content)
    );
}

#[tokio::test]
async fn a_server_error_keeps_the_task_for_the_exit_path() {
    let rig = rig().await;
    rig.web.reply_to_post(500, json!("boom"));
    let content = rig
        .start_call(json!({"message": "Q"}))
        .await
        .expect("join")
        .expect("content");
    assert_eq!(text(&content), rig.resubmit_prompt());
    assert_eq!(rig.service.inflight().len(), 1);
    rig.service.shutdown().await;
    assert!(rig.service.inflight().is_empty());
    assert_eq!(rig.web.closed().len(), 1);
}

#[tokio::test]
async fn a_web_ui_that_is_not_there_fails_the_call_with_the_reason() {
    let rig = rig().await;
    rig.web.stop();
    tokio::time::sleep(ms(50)).await;
    let mut last = String::new();
    for _ in 0..3 {
        let content = rig
            .start_call(json!({"message": "Q"}))
            .await
            .expect("join")
            .expect("content");
        last = text(&content);
    }
    assert!(last.contains("原因：Web UI 没有运行："), "{last}");
    assert_eq!(
        rig.counters(),
        [
            ("created_total", 3),
            ("completed_total", 0),
            ("failed_total", 3)
        ]
    );
    assert!(rig.web.posted().is_empty());
}

#[tokio::test]
async fn arguments_that_cannot_be_used_are_refused_before_a_task_exists() {
    let rig = rig().await;
    let blank = rig
        .start_call(json!({"message": "   "}))
        .await
        .expect("join")
        .expect_err("refused");
    assert_eq!(
        blank,
        ToolFailure::Invalid(
            "Invalid argument: message is empty (a blank message counts as empty). Please ensure 'message' (or alias 'summary'/'prompt') is a non-empty string and 'predefined_options' (or alias 'options'), if provided, is a list of strings or {label, default} objects, then retry.".to_owned()
        )
    );
    let missing = rig
        .start_call(json!({}))
        .await
        .expect("join")
        .expect_err("refused");
    match missing {
        ToolFailure::Invalid(reason) => {
            assert!(reason.starts_with("Invalid argument: message is required. Please ensure"));
        }
        ToolFailure::Cancelled => panic!("not cancelled"),
    }
    assert_eq!(
        rig.counters(),
        [
            ("created_total", 0),
            ("completed_total", 0),
            ("failed_total", 0)
        ]
    );
    assert_eq!(rig.service.failure_streak().count(), 0);
    assert!(rig.web.posted().is_empty());
}

#[tokio::test]
async fn aliases_stand_in_for_a_missing_message_and_options() {
    let rig = rig().await;
    let call = rig.start_call(json!({
        "message": " ",
        "summary": "From summary",
        "prompt": "From prompt",
        "options": ["x", "y"],
    }));
    let posted = rig.web.wait_for_post().await;
    assert_eq!(posted["prompt"], "From summary");
    assert_eq!(posted["predefined_options"], json!(["x", "y"]));
    let task_id = rig.web.first_task_id().await;
    rig.web
        .complete(&task_id, &json!({"text": "bye", "x": 1}), false);
    let content = call.await.expect("join").expect("content");
    assert_eq!(text(&content), format!("bye{PROMPT_SUFFIX_DEFAULT}"));
}

#[tokio::test]
async fn nobody_answering_closes_the_task_and_returns_the_resubmit_sentence() {
    let rig = rig().await;
    let ctx = rig.ctx();
    rig.web.shared.tasks.lock().expect("lock").insert(
        "t1".to_owned(),
        json!({"task_id": "t1", "status": "active"}),
    );
    let started = Instant::now();
    let result = rig
        .service
        .wait_for_task_completion("t1", 1, &ctx)
        .await
        .expect("result");
    assert!(started.elapsed() >= Duration::from_millis(1000));
    assert_eq!(result, json!({"text": rig.resubmit_prompt()}));
    assert_eq!(rig.web.closed(), ["t1"]);
    assert_eq!(
        rig.notifier.retracted.lock().expect("lock").clone(),
        [("t1".to_owned(), None)]
    );
}

#[tokio::test]
async fn a_stretched_countdown_extends_the_wait() {
    let rig = rig().await;
    let ctx = rig.ctx();
    rig.web.shared.tasks.lock().expect("lock").insert(
        "t1".to_owned(),
        json!({"task_id": "t1", "status": "active", "remaining_time": 1.5}),
    );
    let web = &rig.web;
    let waiting = rig.service.wait_for_task_completion("t1", 1, &ctx);
    let answering = async {
        tokio::time::sleep(ms(1700)).await;
        web.complete("t1", &json!({"user_input": "late"}), false);
    };
    let (result, ()) = tokio::join!(waiting, answering);
    assert_eq!(result.expect("result"), json!({"user_input": "late"}));
    assert!(rig.web.closed().is_empty());
}

#[tokio::test]
async fn an_answer_that_comes_while_the_task_is_settled_is_still_returned() {
    let rig = rig_with(
        Timings {
            fetch_retry_backoff: vec![0.0, 0.4],
            ..fast()
        },
        |_| {},
    )
    .await;
    let ctx = rig.ctx();
    rig.web.shared.tasks.lock().expect("lock").insert(
        "t1".to_owned(),
        json!({"task_id": "t1", "status": "active"}),
    );
    let web = &rig.web;
    let waiting = rig.service.wait_for_task_completion("t1", 1, &ctx);
    let answering = async {
        tokio::time::sleep(ms(1250)).await;
        web.complete("t1", &json!({"user_input": "just in time"}), false);
    };
    let (result, ()) = tokio::join!(waiting, answering);
    assert_eq!(
        result.expect("result"),
        json!({"user_input": "just in time"})
    );
    assert!(rig.web.closed().is_empty());
}

#[tokio::test]
async fn a_dead_web_ui_is_revived_every_third_refusal_at_most_three_times() {
    let port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        listener.local_addr().expect("address").port()
    };
    let (service, provider, _) = build(port, fast(), |_| {});
    let ctx = CallContext::detached();
    let result = service
        .wait_for_task_completion("t1", 1, &ctx)
        .await
        .expect("result");
    assert_eq!(
        result,
        json!({"text": Config::default().feedback.resubmit_prompt})
    );
    assert_eq!(*provider.ensured.lock().expect("lock"), 3);
}

#[tokio::test]
async fn cancelling_the_call_closes_the_task_and_answers_nothing() {
    let rig = rig().await;
    let (handle, cancel) = Cancel::new();
    let service = Arc::clone(&rig.service);
    let ctx = CallContext {
        peer: rig.peer.clone(),
        cancel,
    };
    let call = tokio::spawn(async move {
        service
            .interactive_feedback(&args(json!({"message": "Q"})), &ctx)
            .await
    });
    let task_id = rig.web.first_task_id().await;
    tokio::time::sleep(ms(100)).await;
    handle.cancel();
    let outcome = call.await.expect("join");
    assert_eq!(outcome, Err(ToolFailure::Cancelled));
    for _ in 0..200 {
        if !rig.web.closed().is_empty() {
            break;
        }
        tokio::time::sleep(ms(10)).await;
    }
    assert_eq!(rig.web.closed(), std::slice::from_ref(&task_id));
    assert_eq!(
        rig.notifier
            .retracted
            .lock()
            .expect("lock")
            .first()
            .cloned(),
        Some((task_id, None))
    );
    assert_eq!(rig.counters()[2], ("failed_total", 0));
}

#[tokio::test]
async fn cancelling_while_the_task_is_posted_takes_back_the_push_and_closes_it() {
    let rig = rig().await;
    rig.web.delay_post_reply(ms(600));
    let (handle, cancel) = Cancel::new();
    let service = Arc::clone(&rig.service);
    let ctx = CallContext {
        peer: rig.peer.clone(),
        cancel,
    };
    let call = tokio::spawn(async move {
        service
            .interactive_feedback(&args(json!({"message": "Q"})), &ctx)
            .await
    });
    let task_id = rig.web.first_task_id().await;
    handle.cancel();
    assert_eq!(call.await.expect("join"), Err(ToolFailure::Cancelled));
    for _ in 0..300 {
        if !rig.web.closed().is_empty() {
            break;
        }
        tokio::time::sleep(ms(10)).await;
    }
    assert_eq!(rig.web.closed(), std::slice::from_ref(&task_id));
    assert_eq!(
        rig.notifier.retracted.lock().expect("lock").clone(),
        [(task_id, None)]
    );
    let logs = rig.peer.logs.lock().expect("lock").clone();
    assert_eq!(logs.len(), 1, "the wait never started");
}

#[tokio::test]
async fn the_client_hears_a_progress_beat_while_the_call_waits() {
    let mut beating = fast();
    beating.keepalive = ms(50);
    let rig = rig_with(beating, |_| {}).await;
    let call = rig.start_call(json!({"message": "Q"}));
    let task_id = rig.web.first_task_id().await;
    tokio::time::sleep(ms(280)).await;
    rig.web.complete(
        &task_id,
        &json!({"user_input": "x", "selected_options": [], "images": []}),
        false,
    );
    call.await.expect("join").expect("content");
    let beats = rig.peer.progress.lock().expect("lock").clone();
    assert!(beats.len() >= 3, "{beats:?}");
    for pair in beats.windows(2) {
        assert!(pair[1].0 > pair[0].0, "{beats:?}");
    }
    assert_eq!(beats[0].1, "Waiting for human feedback (0 s)");
    let count = beats.len();
    tokio::time::sleep(ms(200)).await;
    assert_eq!(rig.peer.progress.lock().expect("lock").len(), count);
}

#[tokio::test]
async fn the_exit_path_closes_the_tasks_that_are_still_open() {
    let rig = rig().await;
    let target = rig.provider.target().expect("target");
    rig.service.inflight().track("stale-1", &target);
    rig.service.inflight().track("stale-2", &target);
    rig.service.shutdown().await;
    assert_eq!(rig.web.closed(), ["stale-1", "stale-2"]);
    assert!(rig.service.inflight().is_empty());
}

#[tokio::test]
async fn an_image_the_parser_cannot_read_is_reported_inside_the_answer() {
    let rig = rig().await;
    let call = rig.start_call(json!({"message": "Q"}));
    let task_id = rig.web.first_task_id().await;
    rig.web.complete(
        &task_id,
        &json!({"user_input": "x", "images": [{"data": "AAAA", "size": "big"}]}),
        false,
    );
    let content = call.await.expect("join").expect("content");
    assert_eq!(
        text(&content),
        format!(
            "用户输入: x\n\n=== 图片 1 ===\n处理失败: '<' not supported between instances of 'str' and 'int'{PROMPT_SUFFIX_DEFAULT}"
        )
    );
    assert_eq!(rig.counters()[1], ("completed_total", 1));
}

#[tokio::test]
async fn a_port_outside_the_range_fails_the_call_with_the_python_error_text() {
    let rig = rig_with(fast(), |config| config.web_ui.port = 70000).await;
    let mut last = String::new();
    for _ in 0..3 {
        let content = rig
            .start_call(json!({"message": "Q"}))
            .await
            .expect("join")
            .expect("content");
        last = text(&content);
    }
    assert!(
        last.contains(
            "原因：ValueError: Web UI 配置错误: 1 validation error for WebUIConfig port Value error, 端口号必须在 1-65535 范围内，当前值: 70000 [type=value_error, input_value=70000, input_type=int] For further information visit https://errors.pydantic.dev/2.14/v/value_error\n"
        ),
        "{last}"
    );
}

#[tokio::test]
async fn the_wait_floor_raises_a_short_timeout() {
    let rig = rig_with(
        Timings {
            backend_min: 2,
            ..fast()
        },
        |_| {},
    )
    .await;
    rig.web.shared.tasks.lock().expect("lock").insert(
        "t1".to_owned(),
        json!({"task_id": "t1", "status": "active"}),
    );
    let started = Instant::now();
    let result = rig
        .service
        .wait_for_task_completion("t1", 1, &CallContext::detached())
        .await;
    assert!(matches!(result, Ok(Value::Object(_))));
    assert!(started.elapsed() >= Duration::from_millis(2000));
}
