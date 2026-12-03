//! The `interactive_feedback` tool: create a task in the Web UI and wait for the answer.
//!
//! One call checks its arguments, makes sure a Web UI answers, posts the task and then waits.
//! The wait listens to the event stream and polls the task as a safety net. When nobody
//! answers, the call closes the task and returns the sentence that tells the agent to call
//! again. After three failures in a row it says why instead.

use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use serde_json::{Map, Value, json};
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::config::ConfigHandle;
use crate::config::pyrepr;
use crate::constants::{BACKEND_BUFFER, BACKEND_MIN};
use crate::pycompat::{split_whitespace, strip};

use super::local_images::{LocalImages, PreparedPrompt};
use super::notifier::{NewTask, NewTaskNotifier};
use super::options::{CleanedInput, validate_input_with_defaults};
use super::response::{ContentBlock, PyException, parse_structured_response};
use super::settings::{FeedbackSettings, WebUiSettings, calculate_backend_timeout};
use super::taskid;
use super::web_client::{HttpError, HttpErrorKind, Reply, Target, WebClient};
use super::webui::{EnvLookup, WebUiError, WebUiProvider};

const LOGGER: &str = "ai_intervention_agent.server_feedback";

/// Failures in a row after which the tool stops asking the agent to call again at once.
const FAILURE_STREAK_LIMIT: i64 = 3;
const FAILURE_REASON_MAX_CHARS: usize = 400;
const TOKEN_WALL_HINT: &str = "Web UI 开着令牌墙，这个 MCP 服务没有被放行。请检查 network_security.api_token，设好后约 2 秒生效。";

/// Refused connections in a row that count as a dead Web UI, and revivals per wait.
pub const WEB_UI_LOST_PROBES: u32 = 3;
pub const WEB_UI_REVIVE_MAX: u32 = 3;
/// How often the wait looks whether the user stretched the countdown.
const DEADLINE_EXTENSION_PROBE_MAX: i32 = 50;

const SHUTDOWN_CLOSE_REQUEST_TIMEOUT: Duration = Duration::from_secs(1);
const SHUTDOWN_RETRACT_BUDGET: Duration = Duration::from_millis(1500);
const SHUTDOWN_RETRACT_REQUEST_TIMEOUT: Duration = Duration::from_secs(1);

/// The clocks of the wait. The defaults are the ones of the Python server. Tests shorten them.
#[derive(Debug, Clone)]
pub struct Timings {
    /// Pause between polls while the event stream is down.
    pub poll_fast: Duration,
    /// Pause between polls while the event stream is up.
    pub poll_safety_net: Duration,
    /// Pause between progress messages to the client.
    pub keepalive: Duration,
    /// Pauses before each new try to fetch an answer, before the task is closed.
    pub fetch_retry_backoff: Vec<f64>,
    /// The shortest wait of the backend, in seconds.
    pub backend_min: i64,
    /// Seconds added to the remaining countdown when the user stretched it.
    pub backend_buffer: i64,
    /// All the time the exit path has to close the tasks that wait.
    pub shutdown_close_budget: Duration,
    /// How long the call waits for the answer of the client to `roots/list`.
    pub client_roots: Duration,
    /// How long the call waits for the local images of a prompt to be read.
    pub local_images: Duration,
    /// How long the Web UI has to answer the request that creates a task.
    pub post: Duration,
    /// The same when images go with the task. The body is large, so Python gives it more time.
    pub post_with_images: Duration,
}

impl Default for Timings {
    fn default() -> Self {
        Self {
            poll_fast: Duration::from_secs(2),
            poll_safety_net: Duration::from_secs(30),
            keepalive: Duration::from_secs(20),
            fetch_retry_backoff: vec![0.0, 0.1, 0.25, 0.5, 1.0],
            backend_min: BACKEND_MIN,
            backend_buffer: BACKEND_BUFFER,
            shutdown_close_budget: Duration::from_millis(1500),
            client_roots: Duration::from_secs(3),
            local_images: Duration::from_secs(20),
            post: Duration::from_secs(5),
            post_with_images: Duration::from_secs(15),
        }
    }
}

/// Why a tool call did not produce content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolFailure {
    /// The arguments are wrong. The text is the `ToolError` that tells the agent how to retry.
    Invalid(String),
    /// The client cancelled the call. Nothing is answered.
    Cancelled,
}

/// A raised Python exception as far as its description reaches the client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub name: &'static str,
    /// An exception of this project: its message is written for people and stands alone.
    pub own: bool,
    pub message: String,
}

impl Failure {
    fn plain(name: &'static str, message: impl Into<String>) -> Self {
        Self {
            name,
            own: false,
            message: message.into(),
        }
    }

    /// The one-line reason that goes to the agent.
    pub fn describe(&self) -> String {
        let detail = one_line(&self.message, FAILURE_REASON_MAX_CHARS);
        if self.own {
            return if detail.is_empty() {
                self.name.to_owned()
            } else {
                detail
            };
        }
        if detail.is_empty() {
            self.name.to_owned()
        } else {
            format!("{}: {detail}", self.name)
        }
    }
}

impl From<WebUiError> for Failure {
    fn from(error: WebUiError) -> Self {
        match error.class {
            Some(class) => Self::plain(class, error.message),
            None => Self {
                name: "ServiceUnavailableError",
                own: true,
                message: error.message,
            },
        }
    }
}

impl From<HttpError> for Failure {
    fn from(error: HttpError) -> Self {
        Self::plain(error.type_name(), error.message)
    }
}

impl From<PyException> for Failure {
    fn from(error: PyException) -> Self {
        Self::plain(error.kind, error.message)
    }
}

/// What the call needs from the connection it arrived on.
pub trait CallPeer: Send + Sync {
    /// Send a log message to the client. Best effort: it never fails the call.
    fn log_info(&self, message: &str, extra: Map<String, Value>);

    /// Tell the client that the call is alive. Nothing happens when the call has no progress
    /// token.
    fn progress(&self, progress: f64, message: &str);

    /// The workspace folders the client declared, or nothing when it has none or does not answer.
    fn client_roots(&self) -> BoxFuture<'_, Vec<PathBuf>>;
}

/// A peer that hears nothing and has no roots.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoPeer;

impl CallPeer for NoPeer {
    fn log_info(&self, _message: &str, _extra: Map<String, Value>) {}

    fn progress(&self, _progress: f64, _message: &str) {}

    fn client_roots(&self) -> BoxFuture<'_, Vec<PathBuf>> {
        Box::pin(async { Vec::new() })
    }
}

/// The signal that the client cancelled the call.
#[derive(Debug, Clone)]
pub struct Cancel {
    receiver: watch::Receiver<bool>,
}

/// The sending side of [`Cancel`].
#[derive(Debug)]
pub struct CancelHandle {
    sender: watch::Sender<bool>,
}

impl CancelHandle {
    pub fn cancel(&self) {
        self.sender.send_replace(true);
    }
}

impl Cancel {
    pub fn new() -> (CancelHandle, Self) {
        let (sender, receiver) = watch::channel(false);
        (CancelHandle { sender }, Self { receiver })
    }

    /// A signal that never comes.
    pub fn never() -> Self {
        let (_handle, cancel) = Self::new();
        cancel
    }

    pub fn is_cancelled(&self) -> bool {
        *self.receiver.borrow()
    }

    /// Completes when the call is cancelled. Pends for ever when the handle is gone first.
    pub async fn cancelled(&self) {
        let mut receiver = self.receiver.clone();
        loop {
            if *receiver.borrow_and_update() {
                return;
            }
            if receiver.changed().await.is_err() {
                std::future::pending::<()>().await;
            }
        }
    }

    /// Run `future` unless the call is cancelled first.
    async fn guard<T>(&self, future: impl Future<Output = T>) -> Result<T, Cancelled> {
        tokio::select! {
            biased;
            () = self.cancelled() => Err(Cancelled),
            output = future => Ok(output),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Cancelled;

/// One tool call as the flow sees it.
#[derive(Clone)]
pub struct CallContext {
    pub peer: Arc<dyn CallPeer>,
    pub cancel: Cancel,
}

impl CallContext {
    /// A call without a client: nothing is sent, nothing is cancelled.
    pub fn detached() -> Self {
        Self {
            peer: Arc::new(NoPeer),
            cancel: Cancel::never(),
        }
    }

    fn info(&self, message: &str, extra: Value) {
        let Value::Object(extra) = extra else {
            return;
        };
        self.peer.log_info(message, extra);
    }
}

/// The counters that the info resource shows.
#[derive(Debug, Default)]
pub struct Counters {
    created: AtomicU64,
    completed: AtomicU64,
    failed: AtomicU64,
}

impl Counters {
    /// `created_total`, `completed_total` and `failed_total`, in this order.
    pub fn snapshot(&self) -> [(&'static str, u64); 3] {
        [
            ("created_total", self.created.load(Ordering::Relaxed)),
            ("completed_total", self.completed.load(Ordering::Relaxed)),
            ("failed_total", self.failed.load(Ordering::Relaxed)),
        ]
    }
}

/// A count of events in a row.
#[derive(Debug, Default)]
pub struct Streak(AtomicI64);

impl Streak {
    pub fn hit(&self) -> i64 {
        self.0.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub fn clear(&self) {
        self.0.store(0, Ordering::SeqCst);
    }

    pub fn count(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}

/// Tasks this process created and has not seen end, with the Web UI that holds them. The exit
/// path closes what is left.
#[derive(Debug, Default)]
pub struct InFlight {
    tasks: Mutex<Vec<(String, Target)>>,
}

impl InFlight {
    pub fn track(&self, task_id: &str, target: &Target) {
        let mut tasks = self.tasks.lock().unwrap_or_else(PoisonError::into_inner);
        match tasks.iter_mut().find(|(id, _)| id == task_id) {
            Some(entry) => entry.1 = target.clone(),
            None => tasks.push((task_id.to_owned(), target.clone())),
        }
    }

    pub fn untrack(&self, task_id: &str) {
        self.tasks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|(id, _)| id != task_id);
    }

    pub fn snapshot(&self) -> Vec<(String, Target)> {
        self.tasks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn len(&self) -> usize {
        self.tasks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// `" ".join(text.split())`, cut to `limit` characters with an ellipsis.
pub fn one_line(text: &str, limit: usize) -> String {
    let flat = split_whitespace(text).collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= limit {
        return flat;
    }
    let mut cut: String = flat.chars().take(limit.saturating_sub(1)).collect();
    cut.push('…');
    cut
}

/// The text that tells the agent to stop calling, with the reason.
pub fn giving_up_text(streak: i64, reason: &str) -> String {
    format!(
        "【interactive_feedback 暂时不可用】已连续 {streak} 次调用失败，再立刻重试不会有结果。\n\
         原因：{reason}\n\
         请先不要再调用 interactive_feedback：把上面的原因告诉用户，等用户处理好之后再继续。\n\
         (interactive_feedback is unavailable: {streak} consecutive attempts failed. \
         Do not call it again right away; tell the user the reason above and wait until it is fixed.)"
    )
}

/// The `ToolError` text for an argument that cannot be used.
fn invalid_argument(reason: &str) -> String {
    format!(
        "Invalid argument: {reason}. Please ensure 'message' (or alias 'summary'/'prompt') is a \
         non-empty string and 'predefined_options' (or alias 'options'), if provided, is a list \
         of strings or {{label, default}} objects, then retry."
    )
}

fn text_argument<'a>(arguments: &'a Map<String, Value>, name: &str) -> Option<&'a str> {
    arguments.get(name).and_then(Value::as_str)
}

/// The text of a failed response body: the first 200 characters.
fn body_preview(text: &str) -> String {
    text.chars().take(200).collect()
}

/// A task event is `data: {json}`. Anything else on the stream is ignored.
fn completed_event(stripped: &str, task_id: &str) -> Result<bool, ()> {
    let Some(payload) = stripped.strip_prefix("data: ") else {
        return Ok(false);
    };
    let Ok(event) = serde_json::from_str::<Value>(payload) else {
        return Ok(false);
    };
    let Value::Object(event) = event else {
        return Err(());
    };
    Ok(
        event.get("task_id").and_then(Value::as_str) == Some(task_id)
            && event.get("new_status").and_then(Value::as_str) == Some("completed"),
    )
}

/// A flag that tasks wait on and set, like an event of `asyncio`.
#[derive(Debug)]
struct Event {
    sender: watch::Sender<bool>,
}

impl Event {
    fn new() -> Self {
        Self {
            sender: watch::channel(false).0,
        }
    }

    fn set(&self) {
        self.sender.send_replace(true);
    }

    fn clear(&self) {
        self.sender.send_replace(false);
    }

    fn is_set(&self) -> bool {
        *self.sender.borrow()
    }

    async fn wait(&self) {
        let mut receiver = self.sender.subscribe();
        let _ = receiver.wait_for(|set| *set).await;
    }
}

/// Counts refused connections to decide when the Web UI is gone.
#[derive(Debug, Default)]
pub struct LossWatch {
    /// Refused connections in a row.
    pub refused: u32,
    /// Restarts asked for since the Web UI last answered.
    pub revives: u32,
}

/// Only a refused connection says that the process is gone. A timeout, a broken answer or any
/// other error says that something is there, and a restart would only get in its way.
pub fn counts_as_refusal(error: &HttpError) -> bool {
    error.kind == HttpErrorKind::Connect
}

impl LossWatch {
    /// The Web UI answered, with any status: the next outage starts with a full budget.
    pub fn answered(&mut self) {
        self.refused = 0;
        self.revives = 0;
    }

    pub fn refusal(&mut self) {
        self.refused += 1;
    }

    /// Whether to restart the Web UI now. The attempt is counted when the answer is yes.
    pub fn revive_due(&mut self) -> bool {
        if self.revives >= WEB_UI_REVIVE_MAX {
            return false;
        }
        if self.refused < WEB_UI_LOST_PROBES * (self.revives + 1) {
            return false;
        }
        self.revives += 1;
        true
    }
}

struct WaitShared {
    completion: Event,
    stopping: Event,
    sse_connected: Event,
    sse_ended: Event,
    result: Mutex<Option<Value>>,
    watch: Mutex<LossWatch>,
}

impl WaitShared {
    fn new() -> Self {
        Self {
            completion: Event::new(),
            stopping: Event::new(),
            sse_connected: Event::new(),
            sse_ended: Event::new(),
            result: Mutex::new(None),
            watch: Mutex::new(LossWatch::default()),
        }
    }

    fn has_result(&self) -> bool {
        self.result
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    fn set_result(&self, value: Value) {
        *self.result.lock().unwrap_or_else(PoisonError::into_inner) = Some(value);
    }

    fn take_result(&self) -> Option<Value> {
        self.result
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    fn with_watch<T>(&self, action: impl FnOnce(&mut LossWatch) -> T) -> T {
        action(&mut self.watch.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// One wait for one task.
struct WaitRun {
    service: Arc<FeedbackService>,
    task_id: String,
    base: Target,
    shared: WaitShared,
}

/// The tool and everything it shares between calls.
pub struct FeedbackService {
    provider: Arc<dyn WebUiProvider>,
    http: WebClient,
    config: Arc<ConfigHandle>,
    env: EnvLookup,
    notifier: Arc<dyn NewTaskNotifier>,
    images: Arc<dyn LocalImages>,
    timings: Timings,
    counters: Counters,
    failure_streak: Streak,
    unanswered_streak: Streak,
    inflight: InFlight,
}

/// The pieces a [`FeedbackService`] is made of.
pub struct FeedbackParts {
    pub provider: Arc<dyn WebUiProvider>,
    pub http: WebClient,
    pub config: Arc<ConfigHandle>,
    pub env: EnvLookup,
    pub notifier: Arc<dyn NewTaskNotifier>,
    pub images: Arc<dyn LocalImages>,
    pub timings: Timings,
}

impl FeedbackService {
    pub fn new(parts: FeedbackParts) -> Arc<Self> {
        Arc::new(Self {
            provider: parts.provider,
            http: parts.http,
            config: parts.config,
            env: parts.env,
            notifier: parts.notifier,
            images: parts.images,
            timings: parts.timings,
            counters: Counters::default(),
            failure_streak: Streak::default(),
            unanswered_streak: Streak::default(),
            inflight: InFlight::default(),
        })
    }

    pub fn counters(&self) -> &Counters {
        &self.counters
    }

    pub fn failure_streak(&self) -> &Streak {
        &self.failure_streak
    }

    pub fn unanswered_streak(&self) -> &Streak {
        &self.unanswered_streak
    }

    pub fn inflight(&self) -> &InFlight {
        &self.inflight
    }

    pub fn provider(&self) -> &Arc<dyn WebUiProvider> {
        &self.provider
    }

    fn feedback_settings(&self) -> FeedbackSettings {
        FeedbackSettings::from_config(&self.config.snapshot().feedback)
    }

    fn web_settings(&self) -> Result<(WebUiSettings, i64), Failure> {
        WebUiSettings::from_config(&self.config.snapshot(), self.env.as_ref())
            .map_err(|err| Failure::plain("ValueError", err.to_string()))
    }

    /// The Web UI as the configuration names it now, with the token of now.
    fn live_target(&self, base: &Target) -> Target {
        match self.provider.target() {
            Ok(target) if target.base_url == base.base_url => target,
            _ => base.clone(),
        }
    }

    fn failed_call_response(&self, reason: &str) -> Vec<ContentBlock> {
        let streak = self.failure_streak.hit();
        if streak < FAILURE_STREAK_LIMIT {
            return vec![ContentBlock::Text(self.feedback_settings().resubmit_prompt)];
        }
        tracing::warn!(
            target: LOGGER,
            "interactive_feedback 已连续失败 {streak} 次，这次不再让 AI 立即重试：{reason}"
        );
        vec![ContentBlock::Text(giving_up_text(streak, reason))]
    }

    fn bump_failed(&self) {
        self.counters.failed.fetch_add(1, Ordering::Relaxed);
    }

    /// The `interactive_feedback` tool.
    pub async fn interactive_feedback(
        self: &Arc<Self>,
        arguments: &Map<String, Value>,
        ctx: &CallContext,
    ) -> Result<Vec<ContentBlock>, ToolFailure> {
        let resolved_message = resolve_message(arguments);
        let resolved_options = resolve_options(arguments);
        log_ignored_compat_fields(arguments);

        let cleaned =
            match validate_input_with_defaults(&resolved_message, resolved_options.as_deref()) {
                Ok(cleaned) if !cleaned.message.is_empty() => cleaned,
                Ok(_) => {
                    return Err(self.reject("message is empty (a blank message counts as empty)"));
                }
                Err(err) => return Err(self.reject(&err.to_string())),
            };

        match self.run(arguments, cleaned, ctx).await {
            Ok(content) => Ok(content),
            Err(Interrupt::Cancelled) => Err(ToolFailure::Cancelled),
            Err(Interrupt::Failed(failure)) => {
                tracing::error!(target: LOGGER, "interactive_feedback 工具执行失败: {}", failure.message);
                self.bump_failed();
                Ok(self.failed_call_response(&failure.describe()))
            }
        }
    }

    fn reject(&self, reason: &str) -> ToolFailure {
        tracing::warn!(target: LOGGER, "interactive_feedback 参数错误: {reason}");
        ToolFailure::Invalid(invalid_argument(reason))
    }

    async fn run(
        self: &Arc<Self>,
        arguments: &Map<String, Value>,
        cleaned: CleanedInput,
        ctx: &CallContext,
    ) -> Result<Vec<ContentBlock>, Interrupt> {
        let task_id = taskid::generate(taskid::current_dir_name().as_deref());
        let started = Instant::now();
        let message_len = cleaned.message.chars().count();
        let options_count = cleaned.options.len();
        tracing::info!(
            target: LOGGER,
            "event=task.created task_id={task_id} message_len={message_len} options_count={options_count} has_defaults={}",
            if cleaned.defaults.is_empty() { "False" } else { "True" }
        );
        self.counters.created.fetch_add(1, Ordering::Relaxed);
        tracing::info!(
            target: LOGGER,
            "收到反馈请求: prompt_len={message_len} (自动生成task_id: {task_id})"
        );
        ctx.info(
            &format!("Created interactive feedback task {task_id}"),
            json!({"task_id": task_id, "message_len": message_len, "options_count": options_count}),
        );

        let (web, auto_resubmit_timeout) = self.web_settings()?;
        let target = ctx
            .cancel
            .guard(self.provider.ensure_running())
            .await?
            .map_err(Failure::from)?;

        let prepared = ctx
            .cancel
            .guard(self.prepare_local_images(ctx, &cleaned.message, &task_id))
            .await?;
        let mut payload = Map::new();
        payload.insert("task_id".to_owned(), json!(task_id));
        payload.insert("prompt".to_owned(), json!(prepared.prompt));
        payload.insert("predefined_options".to_owned(), json!(cleaned.options));
        payload.insert(
            "predefined_options_defaults".to_owned(),
            json!(cleaned.defaults),
        );
        for name in [
            "feedback_placeholder",
            "header_label",
            "loop_id",
            "loop_objective",
            "loop_phase",
            "success_criteria",
            "iteration_label",
        ] {
            payload.insert(
                name.to_owned(),
                arguments.get(name).cloned().unwrap_or(Value::Null),
            );
        }
        let has_images = !prepared.images.is_empty();
        if has_images {
            payload.insert("prompt_images".to_owned(), Value::Array(prepared.images));
        }
        let payload = Value::Object(payload);

        self.inflight.track(&task_id, &target);
        let job = NewTaskCall {
            task_id: &task_id,
            payload: &payload,
            timeout: if has_images {
                self.timings.post_with_images
            } else {
                self.timings.post
            },
            message: &cleaned.message,
            web: &web,
        };
        let posted = self.post_task(ctx, &target, &job).await;
        match posted {
            Posted::Ok => {}
            Posted::Response(content) => return Ok(content),
            Posted::Cancelled => return Err(Interrupt::Cancelled),
        }

        let backend_timeout = calculate_backend_timeout(
            auto_resubmit_timeout,
            0,
            false,
            self.feedback_settings().timeout,
        );
        tracing::info!(
            target: LOGGER,
            "后端等待时间: {backend_timeout}秒 (前端倒计时: {auto_resubmit_timeout}秒)"
        );
        let keepalive = self.start_keepalive(ctx);
        let waited = self
            .wait_for_task_completion(&task_id, backend_timeout, ctx)
            .await;
        keepalive.abort();
        let _ = keepalive.await;
        let result = waited?;

        // Python reads the settings again when the answer is here, so an edit of the config while
        // the task waited counts for the suffix and for the sentence to resubmit.
        let feedback = self.feedback_settings();
        let has_error = result_has_error(&result)?;
        if has_error {
            let error = result_error_text(&result)?;
            tracing::error!(target: LOGGER, "任务执行失败: {error}, 任务 ID: {task_id}");
            crate::event!(
                target: LOGGER,
                "task.failed",
                task_id = task_id,
                stage = "wait",
                reason = error.chars().take(80).collect::<String>(),
                duration_ms = elapsed_ms(started),
            );
            self.bump_failed();
            return Ok(self
                .failed_call_response(&format!("等待用户答复时出错：{}", one_line(&error, 200))));
        }

        if let Value::Object(map) = &result
            && map.len() == 1
            && let Some(Value::String(text)) = map.get("text")
        {
            crate::event!(
                target: LOGGER,
                "task.failed",
                task_id = task_id,
                stage = "wait",
                reason = "timeout_or_task_lost",
                duration_ms = elapsed_ms(started),
            );
            self.bump_failed();
            self.failure_streak.clear();
            let resubmit = feedback.pick_resubmit_text(text, self.unanswered_streak.hit());
            ctx.info(
                &format!("Task {task_id} timed out or was lost before human feedback arrived"),
                json!({"task_id": task_id}),
            );
            return Ok(vec![ContentBlock::Text(resubmit)]);
        }

        tracing::info!(target: LOGGER, "反馈请求处理完成");
        let duration_ms = elapsed_ms(started);
        tracing::info!(target: LOGGER, "event=task.completed task_id={task_id} duration_ms={duration_ms}");
        self.counters.completed.fetch_add(1, Ordering::Relaxed);
        self.failure_streak.clear();
        let mut result = result;
        let auto_resubmit = matches!(&result, Value::Object(map) if map.get("auto_resubmit") == Some(&Value::Bool(true)));
        if auto_resubmit {
            if let Value::Object(map) = &mut result {
                let typed = map
                    .get("user_input")
                    .filter(|value| pyrepr::py_truthy(value))
                    .map(pyrepr::py_str)
                    .unwrap_or_default();
                let text = feedback.pick_resubmit_text(&typed, self.unanswered_streak.hit());
                map.insert("user_input".to_owned(), Value::String(text));
            }
        } else {
            self.unanswered_streak.clear();
        }
        ctx.info(
            &format!("Received human feedback for task {task_id} (took {duration_ms} ms)"),
            json!({"task_id": task_id, "duration_ms": duration_ms}),
        );

        let loop_phase = text_argument(arguments, "loop_phase");
        let header_label = text_argument(arguments, "header_label");
        let suffix = feedback.suffix_settings();
        match &result {
            Value::Object(map) => {
                if map.contains_key("images")
                    || map.contains_key("user_input")
                    || map.contains_key("selected_options")
                {
                    return Ok(parse_structured_response(
                        &result,
                        &suffix,
                        loop_phase,
                        header_label,
                    )?);
                }
                let legacy = map.get("interactive_feedback");
                if let Some(Value::String(text)) = legacy
                    && !strip(text).is_empty()
                {
                    return Ok(vec![ContentBlock::Text(
                        super::response::append_prompt_suffix(
                            text.clone(),
                            &suffix,
                            loop_phase,
                            header_label,
                        ),
                    )]);
                }
                let fallback = match map.get("text") {
                    Some(Value::String(text)) => text.clone(),
                    _ => pyrepr::py_str(&result),
                };
                Ok(vec![ContentBlock::Text(
                    super::response::append_prompt_suffix(
                        fallback,
                        &suffix,
                        loop_phase,
                        header_label,
                    ),
                )])
            }
            other => Ok(vec![ContentBlock::Text(
                super::response::append_prompt_suffix(
                    pyrepr::py_str(other),
                    &suffix,
                    loop_phase,
                    header_label,
                ),
            )]),
        }
    }

    /// The local images the message links to. Any failure leaves the prompt as written.
    async fn prepare_local_images(
        self: &Arc<Self>,
        ctx: &CallContext,
        message: &str,
        task_id: &str,
    ) -> PreparedPrompt {
        let unchanged = PreparedPrompt::unchanged(message);
        if !self.images.has_candidates(message) {
            return unchanged;
        }
        let setting = Value::Array(
            self.config
                .snapshot()
                .feedback
                .local_image_dirs
                .iter()
                .cloned()
                .map(Value::String)
                .collect(),
        );
        if !self.images.has_directories(&setting) {
            return unchanged;
        }
        let roots = tokio::time::timeout(self.timings.client_roots, ctx.peer.client_roots())
            .await
            .unwrap_or_default();
        let images = Arc::clone(&self.images);
        let message_owned = message.to_owned();
        let task_owned = task_id.to_owned();
        let work = tokio::task::spawn_blocking(move || {
            images.prepare(&setting, &roots, &message_owned, &task_owned)
        });
        match tokio::time::timeout(self.timings.local_images, work).await {
            Ok(Ok(Ok(prepared))) => {
                if !prepared.images.is_empty() || !prepared.skipped.is_empty() {
                    tracing::info!(
                        target: LOGGER,
                        "任务 {task_id} 的本地图片: 已附带 {} 张，跳过 {} 张",
                        prepared.images.len(),
                        prepared.skipped.len()
                    );
                    for skipped in &prepared.skipped {
                        tracing::debug!(
                            target: LOGGER,
                            "本地图片被跳过: {} ({})",
                            pyrepr::repr_text(&skipped.reference),
                            skipped.reason.text()
                        );
                    }
                }
                prepared
            }
            Ok(Ok(Err(failure))) => {
                tracing::warn!(target: LOGGER, "本地图片处理失败，提示词按原文发送: {failure}");
                unchanged
            }
            Ok(Err(err)) => {
                tracing::warn!(target: LOGGER, "本地图片处理失败，提示词按原文发送: JoinError: {err}");
                unchanged
            }
            Err(_) => {
                tracing::warn!(target: LOGGER, "本地图片处理失败，提示词按原文发送: TimeoutError: ");
                unchanged
            }
        }
    }

    /// Post the task, tell the client and the notifier. A failure here ends the call.
    async fn post_task(
        self: &Arc<Self>,
        ctx: &CallContext,
        target: &Target,
        job: &NewTaskCall<'_>,
    ) -> Posted {
        let NewTaskCall {
            task_id,
            payload,
            timeout,
            message,
            web,
        } = *job;
        let live = self.live_target(target);
        let sent = ctx
            .cancel
            .guard(self.http.create_task(&live, payload, timeout))
            .await;
        let reply = match sent {
            Err(Cancelled) => {
                self.cancel_cleanup(task_id, target);
                return Posted::Cancelled;
            }
            Ok(Ok(reply)) => reply,
            Ok(Err(error)) => {
                tracing::error!(
                    target: LOGGER,
                    "添加任务请求失败，无法连接到 Web UI: {}",
                    WebClient::describe(&error)
                );
                tracing::info!(
                    target: LOGGER,
                    "event=task.failed task_id={task_id} stage=notify reason=httpx_error:{}",
                    error.type_name()
                );
                self.bump_failed();
                let detached = self.spawn_close_orphan(task_id, target);
                let _ = detached.await;
                if error.is_connect_refused() {
                    self.inflight.untrack(task_id);
                }
                let reason = format!("连不上 Web UI（{}）", Failure::from(error).describe());
                return Posted::Response(self.failed_call_response(&reason));
            }
        };

        if reply.status != 200 {
            return Posted::Response(self.refused_task(task_id, &reply));
        }

        tracing::info!(target: LOGGER, "任务已通过API添加到队列: {task_id}");
        tracing::info!(
            target: LOGGER,
            "event=task.notified task_id={task_id} host={} port={}",
            target.target_host,
            target.port
        );
        ctx.info(
            &format!("Waiting for human feedback on task {task_id}"),
            json!({"task_id": task_id, "web_ui_host": target.target_host, "web_ui_port": target.port}),
        );
        let notifier = Arc::clone(&self.notifier);
        let message_owned = message.to_owned();
        let task_owned = task_id.to_owned();
        let web_owned = web.clone();
        let dispatch = tokio::task::spawn_blocking(move || {
            notifier.new_task(&NewTask {
                task_id: &task_owned,
                message: &message_owned,
                web_ui: &web_owned,
            });
        });
        match ctx.cancel.guard(dispatch).await {
            Err(Cancelled) => {
                self.cancel_cleanup(task_id, target);
                Posted::Cancelled
            }
            Ok(Err(err)) => {
                tracing::warn!(target: LOGGER, "发送任务通知失败: {err}，任务 {task_id} 已正常创建");
                Posted::Ok
            }
            Ok(Ok(())) => Posted::Ok,
        }
    }

    /// The Web UI answered the new task with something other than 200.
    fn refused_task(&self, task_id: &str, reply: &Reply) -> Vec<ContentBlock> {
        let mut error_detail = "未知错误".to_owned();
        let mut web_ui_error = String::new();
        match reply.json() {
            Some(Value::Object(map)) => {
                if let Some(value) = map.get("error") {
                    error_detail = pyrepr::py_str(value);
                    if let Value::String(text) = value {
                        web_ui_error = text.clone();
                    }
                }
            }
            Some(other) => error_detail = pyrepr::py_str(&other),
            None => {
                tracing::warn!(
                    target: LOGGER,
                    "添加任务失败响应不是有效 JSON: {}",
                    json_error_text(&reply.body)
                );
                let text = reply.text();
                if !text.is_empty() {
                    error_detail = body_preview(&text);
                }
            }
        }
        tracing::error!(
            target: LOGGER,
            "添加任务失败: HTTP {}, 详情: {error_detail}",
            reply.status
        );
        tracing::info!(
            target: LOGGER,
            "event=task.failed task_id={task_id} stage=notify reason=http_{}",
            reply.status
        );
        self.bump_failed();

        let mut reason = format!("Web UI 拒绝了新任务（HTTP {}", reply.status);
        if !web_ui_error.is_empty() {
            reason.push_str(&format!("：{}", one_line(&web_ui_error, 120)));
        }
        reason.push('）');
        if reply.status == 401 {
            reason.push('。');
            reason.push_str(TOKEN_WALL_HINT);
        }
        if reply.status < 500 {
            self.inflight.untrack(task_id);
        }
        self.failed_call_response(&reason)
    }

    /// The call was cancelled after the task may exist: take back the push, close the task.
    fn cancel_cleanup(self: &Arc<Self>, task_id: &str, target: &Target) {
        self.notifier.retract(task_id, None);
        drop(self.spawn_close_orphan(task_id, target));
    }

    /// Close a task that nobody waits for any more. It runs to its end even when the call that
    /// started it is gone.
    fn spawn_close_orphan(self: &Arc<Self>, task_id: &str, target: &Target) -> JoinHandle<()> {
        let service = Arc::clone(self);
        let task_id = task_id.to_owned();
        let target = target.clone();
        tokio::spawn(async move {
            service.close_orphan_task(&task_id, &target).await;
        })
    }

    async fn close_orphan_task(&self, task_id: &str, base: &Target) {
        let target = self.live_target(base);
        match self
            .http
            .close_task(&target, task_id, Duration::from_secs(2))
            .await
        {
            Ok(reply) => {
                if reply.status == 200 {
                    tracing::info!(target: LOGGER, "超时或取消后，已关闭 Web UI 里的孤儿任务: {task_id}");
                } else if reply.status == 404 {
                    tracing::debug!(target: LOGGER, "关闭孤儿任务 {task_id} 时收到非 200: HTTP 404");
                } else {
                    tracing::warn!(
                        target: LOGGER,
                        "关闭孤儿任务 {task_id} 时收到非 200: HTTP {}",
                        reply.status
                    );
                }
                if matches!(reply.status, 200 | 404) {
                    self.inflight.untrack(task_id);
                }
            }
            Err(error) => {
                tracing::debug!(
                    target: LOGGER,
                    "关闭孤儿任务 {task_id} 失败（已忽略）: {}",
                    WebClient::describe(&error)
                );
            }
        }
    }

    /// While the call waits, tell the client every few seconds that it is alive.
    fn start_keepalive(&self, ctx: &CallContext) -> JoinHandle<()> {
        let peer = Arc::clone(&ctx.peer);
        let every = self.timings.keepalive;
        let started = Instant::now();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(every).await;
                let elapsed = started.elapsed().as_secs_f64();
                let rounded = (elapsed * 1000.0).round() / 1000.0;
                peer.progress(
                    rounded,
                    &format!("Waiting for human feedback ({} s)", elapsed as u64),
                );
            }
        })
    }

    /// Wait for the answer to a task with the event stream and with polling.
    ///
    /// Returns the answer of the user. When nobody answers in time it returns the object with
    /// the resubmit sentence, after it closed the task.
    pub async fn wait_for_task_completion(
        self: &Arc<Self>,
        task_id: &str,
        timeout: i64,
        ctx: &CallContext,
    ) -> Result<Value, Interrupt> {
        let timeout = if timeout > 0 {
            timeout.max(self.timings.backend_min)
        } else {
            timeout
        };
        let base = self.provider.target().map_err(Failure::from)?;
        let started = Instant::now();
        let effective_timeout = (timeout > 0).then(|| Duration::from_secs(timeout.unsigned_abs()));
        tracing::info!(
            target: LOGGER,
            "等待任务完成: {task_id}, 超时: {}（SSE + 轮询）",
            if timeout == 0 { "无限等待".to_owned() } else { format!("{timeout}秒") }
        );

        let run = Arc::new(WaitRun {
            service: Arc::clone(self),
            task_id: task_id.to_owned(),
            base,
            shared: WaitShared::new(),
        });
        let sse_task = tokio::spawn(Arc::clone(&run).sse_listener());
        let poll_task = tokio::spawn(Arc::clone(&run).poll_fallback());

        let mut timed_out = false;
        let mut cancelled = false;
        let mut remaining = effective_timeout;
        let mut probes_left = DEADLINE_EXTENSION_PROBE_MAX;
        loop {
            let finished = async {
                match remaining {
                    Some(limit) => tokio::time::timeout(limit, run.shared.completion.wait())
                        .await
                        .is_ok(),
                    None => {
                        run.shared.completion.wait().await;
                        true
                    }
                }
            };
            let Ok(finished) = ctx.cancel.guard(finished).await else {
                cancelled = true;
                break;
            };
            if finished {
                break;
            }
            let extension = if probes_left > 0 {
                match ctx.cancel.guard(run.probe_deadline_extension()).await {
                    Ok(extension) => extension,
                    Err(Cancelled) => {
                        cancelled = true;
                        break;
                    }
                }
            } else {
                None
            };
            probes_left -= 1;
            match extension {
                Some(seconds) if seconds > 0.0 => {
                    remaining = Some(Duration::from_secs_f64(seconds));
                    tracing::info!(
                        target: LOGGER,
                        "任务 {task_id} 倒计时被用户延长，后端继续等待 {seconds:.0}s"
                    );
                }
                _ => {
                    timed_out = true;
                    tracing::info!(
                        target: LOGGER,
                        "任务在等待时间内没有得到回答，返回重新调用的提示: {task_id}, 等待 {:.1}s",
                        started.elapsed().as_secs_f64()
                    );
                    break;
                }
            }
        }

        self.notifier.retract(task_id, None);
        run.shared.stopping.set();
        run.shared.sse_ended.set();
        sse_task.abort();
        poll_task.abort();
        let _ = sse_task.await;
        let _ = poll_task.await;
        let settle = tokio::spawn(Arc::clone(&run).settle_unanswered_task());
        if cancelled {
            return Err(Interrupt::Cancelled);
        }
        let _ = settle.await;

        if let Some(result) = run.shared.take_result() {
            tracing::info!(target: LOGGER, "任务完成: {task_id}");
            self.inflight.untrack(task_id);
            return Ok(result);
        }
        if timed_out {
            return Ok(self.resubmit_object());
        }
        if let Some(result) = run.fetch_result().await {
            self.inflight.untrack(task_id);
            return Ok(result);
        }
        Ok(self.resubmit_object())
    }

    fn resubmit_object(&self) -> Value {
        json!({"text": self.feedback_settings().resubmit_prompt})
    }

    /// The exit path: close the tasks that still wait, take back their pushes and give the
    /// lease back. Best effort and quick.
    pub async fn shutdown(self: &Arc<Self>) {
        self.close_inflight_tasks().await;
        let _ = self.provider.release_lease().await;
    }

    pub async fn close_inflight_tasks(self: &Arc<Self>) {
        let pending = self.inflight.snapshot();
        if pending.is_empty() {
            self.retract_pushes_at_exit(&[]).await;
            return;
        }
        let deadline = Instant::now() + self.timings.shutdown_close_budget;
        let mut closed = 0usize;
        for (task_id, base) in &pending {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            let mut target = self.live_target(base);
            target.max_retries = 0;
            let limit = left.min(SHUTDOWN_CLOSE_REQUEST_TIMEOUT);
            match self.http.close_task(&target, task_id, limit).await {
                Ok(reply) if matches!(reply.status, 200 | 404) => {
                    self.inflight.untrack(task_id);
                    closed += 1;
                }
                Ok(reply) => tracing::debug!(
                    target: LOGGER,
                    "退出前关闭任务 {task_id} 收到非 200: HTTP {}",
                    reply.status
                ),
                Err(error) => tracing::debug!(
                    target: LOGGER,
                    "退出前关闭任务 {task_id} 失败（已忽略）: {}",
                    WebClient::describe(&error)
                ),
            }
        }
        let ids: Vec<String> = pending.iter().map(|(id, _)| id.clone()).collect();
        self.retract_pushes_at_exit(&ids).await;
        if closed > 0 {
            tracing::info!(target: LOGGER, "进程退出前已关闭 {closed} 个还在等待的任务");
        }
        if !self.inflight.is_empty() {
            tracing::warn!(
                target: LOGGER,
                "进程退出前有 {} 个等待中的任务没能关闭，它们会留在 Web UI 里",
                self.inflight.len()
            );
        }
    }

    async fn retract_pushes_at_exit(&self, task_ids: &[String]) {
        let deadline = Instant::now() + SHUTDOWN_RETRACT_BUDGET;
        let notifier = Arc::clone(&self.notifier);
        let ids = task_ids.to_vec();
        if !ids.is_empty() {
            let work = tokio::task::spawn_blocking(move || {
                for id in &ids {
                    notifier.retract(id, Some(SHUTDOWN_RETRACT_REQUEST_TIMEOUT));
                }
            });
            if tokio::time::timeout(SHUTDOWN_RETRACT_BUDGET, work)
                .await
                .is_err()
            {
                tracing::debug!(target: LOGGER, "退出前撤回 Bark 推送没在预算内做完，不再等");
            }
        }
        let notifier = Arc::clone(&self.notifier);
        let left = deadline.saturating_duration_since(Instant::now());
        let waiting = tokio::task::spawn_blocking(move || notifier.wait_for_retractions(left));
        if !matches!(waiting.await, Ok(true)) {
            tracing::debug!(target: LOGGER, "退出前后台撤回 Bark 推送没在预算内做完，不再等");
        }
    }
}

impl WaitRun {
    fn target(&self) -> Target {
        self.service.live_target(&self.base)
    }

    /// Fetch the answer of a task that is done. A 404 means the Web UI lost the task.
    async fn fetch_result(&self) -> Option<Value> {
        let reply = self
            .service
            .http
            .get_task(&self.target(), &self.task_id)
            .await;
        match reply {
            Ok(reply) => {
                self.shared.with_watch(LossWatch::answered);
                if reply.status == 404 {
                    return Some(self.service.resubmit_object());
                }
                if reply.status == 200 {
                    let data = reply.json()?;
                    let data = data.as_object()?;
                    if data.get("success").is_some_and(pyrepr::py_truthy)
                        && let Some(task) = data.get("task").filter(|task| pyrepr::py_truthy(task))
                        && let Some(task) = task.as_object()
                        && task.get("status").and_then(Value::as_str) == Some("completed")
                        && let Some(result) = task
                            .get("result")
                            .filter(|result| pyrepr::py_truthy(result))
                    {
                        return Some(result.clone());
                    }
                }
            }
            Err(error) if counts_as_refusal(&error) => {
                let refused = self.shared.with_watch(|watch| {
                    watch.refusal();
                    watch.refused
                });
                tracing::debug!(
                    target: LOGGER,
                    "获取任务结果失败（连接被拒绝，连续 {refused} 次）: {}",
                    error.message
                );
            }
            Err(error) => {
                tracing::debug!(target: LOGGER, "获取任务结果失败: {}", WebClient::describe(&error));
            }
        }
        None
    }

    async fn sse_listener(self: Arc<Self>) {
        let outcome = self.listen_to_events().await;
        if let Err(message) = outcome {
            tracing::debug!(target: LOGGER, "SSE 监听失败（依赖轮询保底）: {message}");
        }
        self.shared.sse_connected.clear();
        self.shared.sse_ended.set();
    }

    async fn listen_to_events(&self) -> Result<(), String> {
        let mut stream = self
            .service
            .http
            .events(&self.target())
            .await
            .map_err(|error| WebClient::describe(&error))?;
        tracing::debug!(target: LOGGER, "SSE 连接已建立: {}", self.task_id);
        self.shared.sse_connected.set();
        let mut completed_via_sse = false;
        while let Some(line) = stream
            .next_line()
            .await
            .map_err(|error| WebClient::describe(&error))?
        {
            if self.shared.completion.is_set() || self.shared.stopping.is_set() {
                return Ok(());
            }
            let stripped = strip(&line);
            match completed_event(stripped, &self.task_id) {
                Ok(true) => {
                    tracing::info!(target: LOGGER, "SSE 检测到任务完成: {}", self.task_id);
                    completed_via_sse = true;
                    break;
                }
                Ok(false) => {}
                Err(()) => return Err("'list' object has no attribute 'get'".to_owned()),
            }
        }
        drop(stream);
        if completed_via_sse {
            if let Some(result) = self.fetch_result().await {
                self.shared.set_result(result);
            }
            self.shared.completion.set();
        }
        Ok(())
    }

    async fn poll_fallback(self: Arc<Self>) {
        while !self.shared.completion.is_set() {
            if let Some(result) = self.fetch_result().await {
                self.shared.set_result(result);
                self.shared.completion.set();
                return;
            }
            if self.shared.stopping.is_set() {
                return;
            }
            if self.shared.with_watch(LossWatch::revive_due) {
                self.revive_web_ui().await;
                if self.shared.stopping.is_set() {
                    return;
                }
            }
            self.shared.sse_ended.clear();
            let interval = if self.shared.sse_connected.is_set() {
                self.service.timings.poll_safety_net
            } else {
                self.service.timings.poll_fast
            };
            let _ = tokio::time::timeout(interval, self.shared.sse_ended.wait()).await;
        }
    }

    /// The Web UI does not answer: ask the provider for one. A failure only gets logged.
    async fn revive_web_ui(&self) {
        let (refused, revives) = self
            .shared
            .with_watch(|watch| (watch.refused, watch.revives));
        tracing::warn!(
            target: LOGGER,
            "Web UI 没有响应（连续 {refused} 次连接被拒绝），任务 {} 仍在等待，正在重新启动（第 {revives}/{WEB_UI_REVIVE_MAX} 次）",
            self.task_id
        );
        if let Err(error) = self.service.provider.ensure_running().await {
            tracing::warn!(target: LOGGER, "重新启动 Web UI 失败: {error}");
        }
    }

    /// Before the wait gives up: has the user stretched the countdown? The seconds to go on
    /// waiting, or `None`.
    async fn probe_deadline_extension(&self) -> Option<f64> {
        let reply = match self
            .service
            .http
            .get_task(&self.target(), &self.task_id)
            .await
        {
            Ok(reply) => reply,
            Err(error) => {
                tracing::debug!(
                    target: LOGGER,
                    "探测任务剩余倒计时失败（按超时处理）: {}",
                    WebClient::describe(&error)
                );
                return None;
            }
        };
        if reply.status != 200 {
            return None;
        }
        let data = reply.json()?;
        let data = data.as_object()?;
        let task = if data.get("success").is_some_and(pyrepr::py_truthy) {
            data.get("task")
        } else {
            None
        };
        let task = task?.as_object()?;
        if task.get("status").and_then(Value::as_str) == Some("completed") {
            return Some(5.0);
        }
        let remaining = match task.get("remaining_time")? {
            Value::Number(number) => number.as_f64()?,
            _ => return None,
        };
        (remaining > 0.0).then(|| remaining + self.service.timings.backend_buffer as f64)
    }

    /// No answer yet: try to fetch it again, and close the task if there is still none.
    async fn settle_unanswered_task(self: Arc<Self>) {
        if !self.shared.has_result() {
            let backoff = self.service.timings.fetch_retry_backoff.clone();
            for (index, pause) in backoff.iter().enumerate() {
                if *pause > 0.0 {
                    tokio::time::sleep(Duration::from_secs_f64(*pause)).await;
                }
                if let Some(result) = self.fetch_result().await {
                    self.shared.set_result(result);
                    tracing::info!(
                        target: LOGGER,
                        "关闭任务前，第 {}/{} 次重试（退避 {pause:.2}s）取回了结果，不再关闭孤儿任务: {}",
                        index + 1,
                        backoff.len(),
                        self.task_id
                    );
                    break;
                }
            }
        }
        if !self.shared.has_result() {
            self.service
                .close_orphan_task(&self.task_id, &self.base)
                .await;
        }
    }
}

/// What one `POST /api/tasks` and its follow-up need to know.
#[derive(Clone, Copy)]
struct NewTaskCall<'a> {
    task_id: &'a str,
    payload: &'a Value,
    timeout: Duration,
    message: &'a str,
    web: &'a WebUiSettings,
}

enum Posted {
    Ok,
    Response(Vec<ContentBlock>),
    Cancelled,
}

/// Why `run` stopped early.
#[derive(Debug)]
pub enum Interrupt {
    Cancelled,
    Failed(Failure),
}

impl From<Failure> for Interrupt {
    fn from(failure: Failure) -> Self {
        Self::Failed(failure)
    }
}

impl From<Cancelled> for Interrupt {
    fn from(_: Cancelled) -> Self {
        Self::Cancelled
    }
}

impl From<PyException> for Interrupt {
    fn from(error: PyException) -> Self {
        Self::Failed(error.into())
    }
}

/// `message`, or the first non-blank alias `summary` or `prompt` when `message` is missing or
/// blank.
fn resolve_message(arguments: &Map<String, Value>) -> Value {
    let message = arguments.get("message").cloned().unwrap_or(Value::Null);
    let blank = match &message {
        Value::Null => true,
        Value::String(text) => strip(text).is_empty(),
        _ => false,
    };
    if !blank {
        return message;
    }
    let mut resolved = message;
    for alias in ["summary", "prompt"] {
        if let Some(Value::String(text)) = arguments.get(alias)
            && !strip(text).is_empty()
        {
            tracing::info!(
                target: LOGGER,
                "interactive_feedback: 收到 '{alias}' 别名参数，已映射到 'message'"
            );
            resolved = Value::String(text.clone());
            break;
        }
    }
    resolved
}

/// `predefined_options`, or `options` when that is missing and `options` is a list.
fn resolve_options(arguments: &Map<String, Value>) -> Option<Vec<Value>> {
    match arguments.get("predefined_options") {
        Some(Value::Array(items)) => return Some(items.clone()),
        Some(Value::Null) | None => {}
        Some(_) => return None,
    }
    if let Some(Value::Array(items)) = arguments.get("options") {
        tracing::info!(
            target: LOGGER,
            "interactive_feedback: 收到 'options' 别名参数，已映射到 'predefined_options'"
        );
        return Some(items.clone());
    }
    None
}

fn log_ignored_compat_fields(arguments: &Map<String, Value>) {
    const NAMES: [&str; 10] = [
        "project_directory",
        "submit_button_text",
        "timeout",
        "timeout_seconds",
        "feedback_type",
        "priority",
        "language",
        "tags",
        "user_id",
        "task_id",
    ];
    let given: Vec<String> = NAMES
        .iter()
        .filter(|name| match arguments.get(**name) {
            None | Some(Value::Null) => false,
            Some(Value::String(text)) => !text.is_empty(),
            Some(Value::Array(items)) => !items.is_empty(),
            Some(_) => true,
        })
        .map(|name| format!("'{name}'"))
        .collect();
    if !given.is_empty() {
        tracing::debug!(
            target: LOGGER,
            "interactive_feedback: 收到兼容字段（已忽略）: [{}]",
            given.join(", ")
        );
    }
}

/// `"error" in result`, as Python evaluates it for whatever the Web UI stored.
/// Milliseconds since `started`, as the `duration_ms` of an event.
fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn result_has_error(result: &Value) -> Result<bool, Failure> {
    match result {
        Value::Object(map) => Ok(map.contains_key("error")),
        Value::String(text) => Ok(text.contains("error")),
        Value::Array(items) => Ok(items.iter().any(|item| item.as_str() == Some("error"))),
        other => Err(Failure::plain(
            "TypeError",
            format!(
                "argument of type '{}' is not iterable",
                pyrepr::py_type_name(other)
            ),
        )),
    }
}

/// `str(result["error"])`.
fn result_error_text(result: &Value) -> Result<String, Failure> {
    match result {
        Value::Object(map) => Ok(map.get("error").map(pyrepr::py_str).unwrap_or_default()),
        Value::String(_) => Err(Failure::plain(
            "TypeError",
            "string indices must be integers, not 'str'",
        )),
        _ => Err(Failure::plain(
            "TypeError",
            "list indices must be integers or slices, not str",
        )),
    }
}

/// The message of the `JSONDecodeError` that Python raises for a body that is not JSON. Only
/// the common cases have the exact text.
fn json_error_text(body: &[u8]) -> String {
    let text = String::from_utf8_lossy(body);
    let offset = text
        .chars()
        .take_while(|c| matches!(c, ' ' | '\t' | '\n' | '\r'))
        .count();
    let prefix: String = text.chars().take(offset).collect();
    let line = prefix.matches('\n').count() + 1;
    let column = match prefix.rfind('\n') {
        Some(index) => prefix[index + 1..].chars().count() + 1,
        None => offset + 1,
    };
    format!("Expecting value: line {line} column {column} (char {offset})")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_line_squeezes_white_space_and_cuts() {
        assert_eq!(one_line("a  b\n\tc", 10), "a b c");
        assert_eq!(one_line("abcdef", 6), "abcdef");
        assert_eq!(one_line("abcdefg", 6), "abcde…");
        assert_eq!(one_line("", 6), "");
    }

    #[test]
    fn a_failure_is_described_with_its_class_unless_it_is_ours() {
        let plain = Failure::plain("ValueError", "bad\nvalue");
        assert_eq!(plain.describe(), "ValueError: bad value");
        assert_eq!(
            Failure::plain("TimeoutError", "").describe(),
            "TimeoutError"
        );
        let own = Failure {
            name: "ServiceUnavailableError",
            own: true,
            message: "port busy".to_owned(),
        };
        assert_eq!(own.describe(), "port busy");
        let empty = Failure {
            name: "ServiceUnavailableError",
            own: true,
            message: String::new(),
        };
        assert_eq!(empty.describe(), "ServiceUnavailableError");
    }

    #[test]
    fn a_long_failure_text_is_cut_at_400_characters() {
        let long = Failure::plain("ValueError", "x".repeat(500)).describe();
        let detail = long.strip_prefix("ValueError: ").expect("prefix");
        assert_eq!(detail.chars().count(), 400);
        assert!(detail.ends_with('…'));
        let exact = Failure::plain("ValueError", "y".repeat(400)).describe();
        assert!(!exact.contains('…'));
    }

    #[test]
    fn the_giving_up_text_names_the_streak_and_the_reason() {
        let text = giving_up_text(3, "boom");
        assert!(text.starts_with("【interactive_feedback 暂时不可用】已连续 3 次调用失败"));
        assert!(text.contains("\n原因：boom\n"));
        assert!(text.ends_with("wait until it is fixed.)"));
    }

    #[test]
    fn the_loss_watch_asks_for_a_revive_on_every_third_refusal_at_most_three_times() {
        let mut watch = LossWatch::default();
        let mut due = Vec::new();
        for round in 1..=12 {
            watch.refusal();
            if watch.revive_due() {
                due.push(round);
            }
        }
        assert_eq!(due, [3, 6, 9]);
        watch.answered();
        assert_eq!((watch.refused, watch.revives), (0, 0));
    }

    #[test]
    fn events_complete_only_for_this_task() {
        let line = r#"data: {"task_id": "t1", "new_status": "completed"}"#;
        assert_eq!(completed_event(line, "t1"), Ok(true));
        assert_eq!(completed_event(line, "t2"), Ok(false));
        assert_eq!(completed_event(": keepalive", "t1"), Ok(false));
        assert_eq!(completed_event("data: not json", "t1"), Ok(false));
        assert_eq!(completed_event("data: [1]", "t1"), Err(()));
        assert_eq!(
            completed_event(r#"data: {"task_id": "t1", "new_status": "active"}"#, "t1"),
            Ok(false)
        );
    }

    #[test]
    fn the_message_falls_back_to_the_first_non_blank_alias() {
        let arguments = |value: Value| value.as_object().cloned().unwrap_or_default();
        assert_eq!(
            resolve_message(&arguments(json!({"message": "m", "summary": "s"}))),
            json!("m")
        );
        assert_eq!(
            resolve_message(&arguments(
                json!({"message": "  ", "summary": " ", "prompt": "p"})
            )),
            json!("p")
        );
        assert_eq!(
            resolve_message(&arguments(json!({"summary": "s", "prompt": "p"}))),
            json!("s")
        );
        assert_eq!(resolve_message(&arguments(json!({}))), Value::Null);
        assert_eq!(
            resolve_message(&arguments(json!({"message": "  "}))),
            json!("  ")
        );
    }

    #[test]
    fn options_fall_back_to_the_alias_only_when_missing() {
        let arguments = |value: Value| value.as_object().cloned().unwrap_or_default();
        assert_eq!(
            resolve_options(&arguments(
                json!({"predefined_options": ["a"], "options": ["b"]})
            )),
            Some(vec![json!("a")])
        );
        assert_eq!(
            resolve_options(&arguments(
                json!({"predefined_options": [], "options": ["b"]})
            )),
            Some(Vec::new())
        );
        assert_eq!(
            resolve_options(&arguments(json!({"options": ["b"]}))),
            Some(vec![json!("b")])
        );
        assert_eq!(resolve_options(&arguments(json!({"options": null}))), None);
    }

    #[test]
    fn the_error_check_follows_python_for_odd_results() {
        assert_eq!(result_has_error(&json!({"error": 1})), Ok(true));
        assert_eq!(result_has_error(&json!({"text": 1})), Ok(false));
        assert_eq!(result_has_error(&json!("an error")), Ok(true));
        assert_eq!(result_has_error(&json!(["error"])), Ok(true));
        assert_eq!(result_has_error(&json!(["x"])), Ok(false));
        assert!(result_has_error(&json!(5)).is_err());
        assert!(result_has_error(&json!(true)).is_err());
    }

    #[test]
    fn the_json_error_names_the_first_character_that_is_not_json() {
        assert_eq!(
            json_error_text(b""),
            "Expecting value: line 1 column 1 (char 0)"
        );
        assert_eq!(
            json_error_text(b"  \n <html>"),
            "Expecting value: line 2 column 2 (char 4)"
        );
    }

    #[test]
    fn in_flight_tasks_keep_their_order_and_replace_duplicates() {
        let inflight = InFlight::default();
        let target = Target {
            host: "h".to_owned(),
            target_host: "h".to_owned(),
            port: 1,
            base_url: "http://h:1".to_owned(),
            token: None,
            timeout: Duration::from_secs(1),
            max_retries: 0,
        };
        inflight.track("a", &target);
        inflight.track("b", &target);
        inflight.track("a", &target);
        let ids: Vec<String> = inflight.snapshot().into_iter().map(|(id, _)| id).collect();
        assert_eq!(ids, ["a", "b"]);
        inflight.untrack("a");
        assert_eq!(inflight.len(), 1);
        inflight.untrack("missing");
        assert_eq!(inflight.len(), 1);
    }
}
