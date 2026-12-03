//! The notifier of the MCP process on a real notification manager and the real Bark channel, with
//! a fake Bark server in place of the phone service.
//!
//! Only the Bark channel is on. The system and sound channels stay off, so these tests make no
//! noise and show no desktop notification. The unit tests of the notifier use a channel that only
//! writes down its calls. These tests show what reaches the server: one push for a task, the
//! delete that takes it back, and what the exit path sends for every task that is still open.

mod fake_web_ui;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ai_intervention_agent::clock::SystemClock;
use ai_intervention_agent::config::{Config, ConfigHandle, NotificationConfig};
use ai_intervention_agent::mcp::feedback::{
    CallContext, CallPeer, Cancel, FeedbackParts, FeedbackService, Timings, ToolFailure,
};
use ai_intervention_agent::mcp::local_images::PassThrough;
use ai_intervention_agent::mcp::notifier::{ManagerNotifier, NewTask, NewTaskNotifier};
use ai_intervention_agent::mcp::response::ContentBlock;
use ai_intervention_agent::mcp::settings::WebUiSettings;
use ai_intervention_agent::mcp::web_client::{Target, WebClient};
use ai_intervention_agent::mcp::webui::{AttachOnly, EnvLookup, WebUiProvider};
use ai_intervention_agent::notify::retract::push_id;
use aiia_contract::fake_bark::{FakeBark, Reply, Seen, closed_port_url};
use fake_web_ui::MockWebUi;
use futures_util::future::BoxFuture;
use serde_json::{Map, Value, json};
use tokio::runtime::Handle;

/// How long a test waits for a request that a background task sends.
const WAIT: Duration = Duration::from_secs(5);
/// How long a test waits to be sure that no more requests come.
const QUIET: Duration = Duration::from_millis(400);
const DEVICE_KEY: &str = "device-key-1";
const TITLE: &str = "New question from your AI";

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
        ..Timings::default()
    }
}

/// A client that is told nothing and shows nothing.
struct Quiet;

impl CallPeer for Quiet {
    fn log_info(&self, _message: &str, _extra: Map<String, Value>) {}

    fn progress(&self, _progress: f64, _message: &str) {}

    fn client_roots(&self) -> BoxFuture<'_, Vec<PathBuf>> {
        Box::pin(async { Vec::new() })
    }
}

/// A reply that the server holds back for longer than any test waits.
fn stuck() -> Reply {
    Reply {
        delay_ms: 10_000,
        ..Reply::success()
    }
}

struct Rig {
    web: MockWebUi,
    bark: FakeBark,
    config: Arc<ConfigHandle>,
    notifier: Arc<ManagerNotifier>,
    service: Arc<FeedbackService>,
    target: Target,
}

impl Rig {
    /// Notifications on, Bark the only channel, the push of a task withdrawable.
    async fn start() -> Self {
        Self::start_with(Vec::new(), |_, _| {}).await
    }

    async fn start_with(
        replies: Vec<Reply>,
        edit: impl FnOnce(&mut NotificationConfig, &FakeBark),
    ) -> Self {
        let web = MockWebUi::start().await;
        let bark = FakeBark::start(replies).expect("a fake Bark server");
        let mut config = Config::default();
        config.web_ui.port = i64::from(web.port);
        config.web_ui.http_max_retries = 0;
        config.network_security.bind_interface = "127.0.0.1".to_owned();
        config.notification = NotificationConfig {
            enabled: true,
            web_enabled: false,
            sound_enabled: false,
            system_enabled: false,
            bark_enabled: true,
            bark_url: format!("{}/push", bark.base_url()),
            bark_device_key: DEVICE_KEY.to_owned(),
            bark_retract: true,
            ..NotificationConfig::default()
        };
        edit(&mut config.notification, &bark);
        let config = Arc::new(ConfigHandle::new(config));
        let notifier = Arc::new(ManagerNotifier::for_process(
            &config,
            Arc::new(SystemClock::new()),
            Handle::current(),
        ));
        let env: EnvLookup = Arc::new(|_| None);
        let http = WebClient::new().expect("client");
        let provider = Arc::new(
            AttachOnly::new(Arc::clone(&config), env.clone(), http.clone()).expect("provider"),
        );
        let target = provider.target().expect("target");
        let service = FeedbackService::new(FeedbackParts {
            provider: provider.clone(),
            http,
            config: Arc::clone(&config),
            env,
            notifier: notifier.clone(),
            images: Arc::new(PassThrough),
            timings: fast(),
        });
        Self {
            web,
            bark,
            config,
            notifier,
            service,
            target,
        }
    }

    /// `new_task` as the tool runs it: on a thread that may block.
    async fn new_task(&self, task_id: &str, message: &str) {
        let notifier = Arc::clone(&self.notifier);
        let (task_id, message) = (task_id.to_owned(), message.to_owned());
        tokio::task::spawn_blocking(move || {
            notifier.new_task(&NewTask {
                task_id: &task_id,
                message: &message,
                web_ui: &web_ui_settings(),
            });
        })
        .await
        .expect("the thread ends");
    }

    /// `retract` with a time limit, on a thread that may block.
    async fn retract_within(&self, task_id: &str, limit: Duration) {
        let notifier = Arc::clone(&self.notifier);
        let task_id = task_id.to_owned();
        tokio::task::spawn_blocking(move || notifier.retract(&task_id, Some(limit)))
            .await
            .expect("the thread ends");
    }

    /// `wait_for_retractions`, on a thread that may block.
    async fn wait_for_retractions(&self, limit: Duration) -> bool {
        let notifier = Arc::clone(&self.notifier);
        tokio::task::spawn_blocking(move || notifier.wait_for_retractions(limit))
            .await
            .expect("the thread ends")
    }

    fn start_call(
        &self,
        arguments: Value,
        cancel: Cancel,
    ) -> tokio::task::JoinHandle<Result<Vec<ContentBlock>, ToolFailure>> {
        let service = Arc::clone(&self.service);
        let ctx = CallContext {
            peer: Arc::new(Quiet),
            cancel,
        };
        let arguments = arguments.as_object().cloned().unwrap_or_default();
        tokio::spawn(async move { service.interactive_feedback(&arguments, &ctx).await })
    }

    /// What the server has seen so far, parsed.
    fn bodies(&self) -> Vec<Value> {
        bodies(&self.bark.seen())
    }
}

fn web_ui_settings() -> WebUiSettings {
    WebUiSettings {
        host: "127.0.0.1".to_owned(),
        port: 8080,
        language: "en".to_owned(),
        timeout: 30,
        max_retries: 3,
        retry_delay: 1.0,
        external_base_url: String::new(),
        mdns_hostname: "ai.local".to_owned(),
        trusted_hosts: Vec::new(),
        replace_older_web_ui: true,
    }
}

fn bodies(seen: &[Seen]) -> Vec<Value> {
    seen.iter()
        .map(|request| serde_json::from_str(&request.body).expect("a JSON body"))
        .collect()
}

/// The body of the request that takes the push of `task_id` back, key order included.
fn delete_body(task_id: &str) -> String {
    json!({"device_key": DEVICE_KEY, "id": push_id(task_id), "delete": "1"}).to_string()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_task_sends_one_push_that_names_the_task() {
    let rig = Rig::start().await;
    rig.new_task("t-1", "Ship it?").await;

    let seen = rig.bark.wait_for(1, WAIT);
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].method, "POST");
    assert_eq!(seen[0].path, "/push");
    let body = &bodies(&seen)[0];
    assert_eq!(body["title"], TITLE);
    assert_eq!(body["body"], "Ship it?");
    assert_eq!(body["device_key"], DEVICE_KEY);
    assert_eq!(body["id"], push_id("t-1"));
    assert!(body.get("markdown").is_none(), "markdown is off");
    assert_eq!(rig.bark.wait_for(2, QUIET).len(), 1, "one push, not more");
}

#[test]
fn the_id_of_a_push_is_made_from_the_task_id() {
    let id = push_id("t-1");
    let digits = id.strip_prefix("aiia-").expect("the prefix");
    assert_eq!(digits.len(), 32);
    assert!(
        digits
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_uppercase())
    );
    assert_ne!(push_id("t-2"), id);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_push_shows_the_start_of_a_long_prompt_and_markdown_holds_all_of_it() {
    let rig = Rig::start_with(Vec::new(), |notification, _| {
        notification.bark_markdown = true
    })
    .await;
    let prompt = "abcdefghij".repeat(20);
    rig.new_task("t-1", &prompt).await;

    let body = rig.bodies().remove(0);
    assert_eq!(body["body"], format!("{}...", &prompt[..100]));
    assert_eq!(body["markdown"], prompt.as_str());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_withdrawal_without_a_timeout_runs_in_the_background_and_the_wait_sees_it() {
    let rig = Rig::start().await;
    rig.new_task("t-1", "Ship it?").await;

    // The path of a call that ended: async code, no timeout, return at once.
    rig.notifier.retract("t-1", None);
    assert!(rig.wait_for_retractions(WAIT).await);

    let seen = rig.bark.wait_for(2, WAIT);
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[1].method, "POST");
    assert_eq!(seen[1].path, "/push");
    assert_eq!(seen[1].body, delete_body("t-1"));
    assert_eq!(bodies(&seen)[0]["id"], bodies(&seen)[1]["id"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_withdrawal_without_a_timeout_works_from_a_thread_that_has_no_runtime() {
    let rig = Rig::start().await;
    rig.new_task("t-1", "Ship it?").await;

    let notifier = Arc::clone(&rig.notifier);
    std::thread::spawn(move || notifier.retract("t-1", None))
        .join()
        .expect("the thread ends");
    assert!(rig.wait_for_retractions(WAIT).await);

    assert_eq!(rig.bark.wait_for(2, WAIT)[1].body, delete_body("t-1"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_withdrawal_with_a_timeout_is_done_when_the_call_returns() {
    let rig = Rig::start().await;
    rig.new_task("t-1", "Ship it?").await;

    rig.retract_within("t-1", Duration::from_secs(1)).await;

    let seen = rig.bark.seen();
    assert_eq!(seen.len(), 2, "no waiting needed: the request is sent");
    assert_eq!(seen[1].body, delete_body("t-1"));
    assert!(rig.wait_for_retractions(ms(100)).await);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_withdrawal_takes_back_the_push_of_its_own_task_only() {
    let rig = Rig::start().await;
    rig.new_task("t-1", "First").await;
    rig.new_task("t-2", "Second").await;

    rig.retract_within("t-2", Duration::from_secs(1)).await;

    let seen = rig.bark.seen();
    assert_eq!(seen.len(), 3);
    assert_eq!(seen[2].body, delete_body("t-2"));
    // The first task is still open, so it keeps its push and its id.
    rig.retract_within("t-1", Duration::from_secs(1)).await;
    assert_eq!(rig.bark.seen()[3].body, delete_body("t-1"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_task_that_ended_before_its_push_is_never_pushed() {
    let rig = Rig::start().await;
    rig.retract_within("t-1", Duration::from_secs(1)).await;
    rig.new_task("t-1", "Ship it?").await;

    assert!(rig.bark.wait_for(1, QUIET).is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_task_that_was_taken_back_twice_sends_one_delete() {
    let rig = Rig::start().await;
    rig.new_task("t-1", "Ship it?").await;

    rig.retract_within("t-1", Duration::from_secs(1)).await;
    rig.retract_within("t-1", Duration::from_secs(1)).await;
    rig.notifier.retract("t-1", None);
    assert!(rig.wait_for_retractions(WAIT).await);

    assert_eq!(rig.bark.wait_for(3, QUIET).len(), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn with_retraction_off_the_push_has_no_id_and_nothing_is_taken_back() {
    let rig = Rig::start_with(Vec::new(), |notification, _| {
        notification.bark_retract = false
    })
    .await;
    rig.new_task("t-1", "Ship it?").await;

    assert!(rig.bodies()[0].get("id").is_none());
    rig.retract_within("t-1", Duration::from_secs(1)).await;
    rig.notifier.retract("t-1", None);
    assert!(rig.wait_for_retractions(WAIT).await);
    assert_eq!(rig.bark.wait_for(2, QUIET).len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn with_bark_off_nothing_is_sent_and_a_withdrawal_is_silent() {
    let rig = Rig::start_with(Vec::new(), |notification, _| {
        notification.bark_enabled = false
    })
    .await;
    rig.new_task("t-1", "Ship it?").await;
    rig.retract_within("t-1", Duration::from_secs(1)).await;
    rig.notifier.retract("t-1", None);

    assert!(rig.wait_for_retractions(WAIT).await);
    assert!(rig.bark.wait_for(1, QUIET).is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn notifications_that_are_off_send_nothing() {
    let rig = Rig::start_with(Vec::new(), |notification, _| notification.enabled = false).await;
    rig.new_task("t-1", "Ship it?").await;

    assert!(rig.bark.wait_for(1, QUIET).is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_change_in_the_config_is_in_force_for_the_next_task() {
    let rig = Rig::start().await;
    rig.new_task("t-1", "First").await;

    let mut changed = (*rig.config.snapshot()).clone();
    changed.notification.bark_device_key = "device-key-2".to_owned();
    rig.config.replace(changed);
    rig.new_task("t-2", "Second").await;

    let bodies = rig.bodies();
    assert_eq!(bodies[0]["device_key"], DEVICE_KEY);
    assert_eq!(bodies[1]["device_key"], "device-key-2");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_withdrawal_with_a_timeout_waits_no_longer_than_that_for_a_server_that_is_stuck() {
    let rig = Rig::start_with(vec![Reply::success(), stuck()], |_, _| {}).await;
    rig.new_task("t-1", "Ship it?").await;

    let started = Instant::now();
    rig.retract_within("t-1", ms(200)).await;
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "took {:?}",
        started.elapsed()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_wait_says_no_when_a_withdrawal_is_still_running_at_the_limit() {
    let rig = Rig::start_with(vec![Reply::success(), stuck()], |_, _| {}).await;
    rig.new_task("t-1", "Ship it?").await;
    rig.notifier.retract("t-1", None);

    let started = Instant::now();
    assert!(!rig.wait_for_retractions(ms(200)).await);
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "took {:?}",
        started.elapsed()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_server_that_cannot_be_reached_fails_neither_the_new_task_nor_the_withdrawal() {
    let dead = closed_port_url().expect("a closed port");
    let rig = Rig::start_with(Vec::new(), move |notification, _| {
        notification.bark_url = format!("{dead}/push");
        notification.retry_count = 0;
        notification.retry_delay = 0;
    })
    .await;

    rig.new_task("t-1", "Ship it?").await;
    rig.retract_within("t-1", Duration::from_secs(1)).await;
    rig.notifier.retract("t-1", None);
    assert!(rig.wait_for_retractions(WAIT).await);
    assert!(rig.bark.seen().is_empty(), "the fake server was not asked");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_exit_path_takes_back_every_open_task_and_waits_for_the_server() {
    let rig = Rig::start().await;
    for id in ["a", "b", "c"] {
        rig.new_task(id, "Open question").await;
        rig.service.inflight().track(id, &rig.target);
    }
    assert_eq!(rig.bark.seen().len(), 3);

    rig.service.shutdown().await;

    // The deletes are sent before the exit path returns, one for each task, in the order of the
    // list.
    let seen = rig.bark.seen();
    assert_eq!(seen.len(), 6);
    for (at, id) in ["a", "b", "c"].into_iter().enumerate() {
        assert_eq!(seen[3 + at].body, delete_body(id));
    }
    assert_eq!(rig.web.closed(), ["a", "b", "c"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_exit_path_stays_in_its_budget_when_the_bark_server_does_not_answer() {
    let rig = Rig::start_with(vec![Reply::success(), stuck(), stuck()], |_, _| {}).await;
    rig.new_task("a", "Open question").await;
    rig.service.inflight().track("a", &rig.target);

    let started = Instant::now();
    rig.service.shutdown().await;
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "the exit took {:?}",
        started.elapsed()
    );
    assert_eq!(rig.bark.seen().len(), 2, "the delete was tried once");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_call_pushes_at_the_start_and_takes_the_push_back_when_it_is_answered() {
    let rig = Rig::start().await;
    let call = rig.start_call(json!({"message": "Pick one"}), Cancel::never());
    let task_id = rig.web.first_task_id().await;

    let pushed = rig.bark.wait_for(1, WAIT);
    assert_eq!(pushed.len(), 1);
    let body = &bodies(&pushed)[0];
    assert_eq!(body["body"], "Pick one");
    assert_eq!(body["id"], push_id(&task_id));

    rig.web.complete(
        &task_id,
        &json!({"user_input": "hello", "selected_options": [], "images": []}),
        false,
    );
    call.await.expect("join").expect("an answer");

    let seen = rig.bark.wait_for(2, WAIT);
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[1].body, delete_body(&task_id));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cancelled_call_takes_the_push_back() {
    let rig = Rig::start().await;
    let (handle, cancel) = Cancel::new();
    let call = rig.start_call(json!({"message": "Pick one"}), cancel);
    let task_id = rig.web.first_task_id().await;
    assert_eq!(rig.bark.wait_for(1, WAIT).len(), 1);

    handle.cancel();
    assert_eq!(call.await.expect("join"), Err(ToolFailure::Cancelled));

    let seen = rig.bark.wait_for(2, WAIT);
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[1].body, delete_body(&task_id));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_task_the_web_ui_lost_still_takes_the_push_back() {
    let rig = Rig::start().await;
    rig.web.answer_gets_with(404);
    let call = rig.start_call(json!({"message": "Pick one"}), Cancel::never());
    let task_id = rig.web.first_task_id().await;
    call.await.expect("join").expect("the resubmit sentence");

    let seen = rig.bark.wait_for(2, WAIT);
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[1].body, delete_body(&task_id));
}
