//! What a call does when the work on local images goes wrong: the prompt goes out as written, the
//! task still runs and ends, and the exit path still gives the lease of the Web UI back.
//!
//! Python wraps the whole step in `_prepare_local_images`, which never raises. A failure, a panic
//! in the worker and a deadline all end in the same place: the message as the agent wrote it.
//! The roots of the client have a deadline of their own, and a client that never answers does not
//! hold the call. The timings are shortened here, and the defaults are 3 s and 20 s.

mod fake_web_ui;

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::mcp::feedback::{
    CallContext, CallPeer, Cancel, FeedbackParts, FeedbackService, Timings, ToolFailure,
};
use ai_intervention_agent::mcp::local_images::{
    ImageFailure, LocalImages, PreparedPrompt, Reason, SkippedImage,
};
use ai_intervention_agent::mcp::notifier::{NewTask, NewTaskNotifier};
use ai_intervention_agent::mcp::response::ContentBlock;
use ai_intervention_agent::mcp::web_client::{Target, WebClient};
use ai_intervention_agent::mcp::webui::{AttachOnly, EnvLookup, WebUiError, WebUiProvider};
use fake_web_ui::MockWebUi;
use futures_util::future::BoxFuture;
use serde_json::{Map, Value, json};

const MESSAGE: &str = "look at ![shot](/work/a.png) please";

fn ms(value: u64) -> Duration {
    Duration::from_millis(value)
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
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
        client_roots: ms(150),
        local_images: ms(150),
    }
}

/// What the image job of the double does.
enum Job {
    Fail,
    Panic,
    /// Blocks for this long, then returns the prompt as it was.
    Sleep(Duration),
    /// Reads one image: the path in the prompt becomes a link to the task, and one image goes
    /// with the task.
    ReadOne,
}

struct Images {
    job: Job,
    roots_seen: Mutex<Vec<Vec<PathBuf>>>,
}

impl Images {
    fn new(job: Job) -> Arc<Self> {
        Arc::new(Self {
            job,
            roots_seen: Mutex::new(Vec::new()),
        })
    }
}

impl LocalImages for Images {
    fn has_candidates(&self, _message: &str) -> bool {
        true
    }

    fn has_directories(&self, _setting: &Value) -> bool {
        true
    }

    fn prepare(
        &self,
        _setting: &Value,
        client_roots: &[PathBuf],
        message: &str,
        task_id: &str,
    ) -> Result<PreparedPrompt, ImageFailure> {
        lock(&self.roots_seen).push(client_roots.to_vec());
        match &self.job {
            Job::Fail => Err(ImageFailure("OSError: disk gone".to_owned())),
            Job::Panic => panic!("the image job panicked"),
            Job::Sleep(time) => {
                thread::sleep(*time);
                Ok(PreparedPrompt::unchanged(message))
            }
            Job::ReadOne => Ok(PreparedPrompt {
                prompt: message.replace("/work/a.png", &format!("/api/tasks/{task_id}/images/0")),
                images: vec![json!({"data": "iVBORw0KGgo=", "mime_type": "image/png"})],
                skipped: vec![SkippedImage {
                    reference: "x".to_owned(),
                    reason: Reason::NotFound,
                }],
            }),
        }
    }
}

/// How the client answers `roots/list`.
enum Roots {
    Answer(Vec<PathBuf>),
    Never,
}

struct Peer {
    roots: Roots,
}

impl CallPeer for Peer {
    fn log_info(&self, _message: &str, _extra: Map<String, Value>) {}

    fn progress(&self, _progress: f64, _message: &str) {}

    fn client_roots(&self) -> BoxFuture<'_, Vec<PathBuf>> {
        match &self.roots {
            Roots::Answer(list) => {
                let list = list.clone();
                Box::pin(async move { list })
            }
            Roots::Never => Box::pin(std::future::pending()),
        }
    }
}

struct Quiet;

impl NewTaskNotifier for Quiet {
    fn new_task(&self, _task: &NewTask<'_>) {}

    fn retract(&self, _task_id: &str, _timeout: Option<Duration>) {}

    fn wait_for_retractions(&self, _timeout: Duration) -> bool {
        true
    }
}

/// Counts how often the lease of the Web UI is given back.
struct Leasing {
    inner: AttachOnly,
    released: AtomicUsize,
}

impl WebUiProvider for Leasing {
    fn target(&self) -> Result<Target, WebUiError> {
        self.inner.target()
    }

    fn ensure_running(&self) -> BoxFuture<'_, Result<Target, WebUiError>> {
        self.inner.ensure_running()
    }

    fn release_lease(&self) -> BoxFuture<'_, Option<Value>> {
        self.released.fetch_add(1, Ordering::SeqCst);
        self.inner.release_lease()
    }
}

struct Rig {
    web: MockWebUi,
    service: Arc<FeedbackService>,
    provider: Arc<Leasing>,
    images: Arc<Images>,
}

impl Rig {
    async fn start(job: Job, timings: Timings) -> Self {
        let web = MockWebUi::start().await;
        let mut config = Config::default();
        config.web_ui.port = i64::from(web.port);
        config.web_ui.http_max_retries = 0;
        config.network_security.bind_interface = "127.0.0.1".to_owned();
        let config = Arc::new(ConfigHandle::new(config));
        let env: EnvLookup = Arc::new(|_| None);
        let http = WebClient::new().expect("client");
        let provider = Arc::new(Leasing {
            inner: AttachOnly::new(config.clone(), env.clone(), http.clone()).expect("provider"),
            released: AtomicUsize::new(0),
        });
        let images = Images::new(job);
        let service = FeedbackService::new(FeedbackParts {
            provider: provider.clone(),
            http,
            config,
            env,
            notifier: Arc::new(Quiet),
            images: images.clone(),
            timings,
        });
        Self {
            web,
            service,
            provider,
            images,
        }
    }

    fn start_call(
        &self,
        roots: Roots,
        cancel: Cancel,
    ) -> tokio::task::JoinHandle<Result<Vec<ContentBlock>, ToolFailure>> {
        let service = Arc::clone(&self.service);
        let ctx = CallContext {
            peer: Arc::new(Peer { roots }),
            cancel,
        };
        let arguments = json!({"message": MESSAGE})
            .as_object()
            .cloned()
            .unwrap_or_default();
        tokio::spawn(async move { service.interactive_feedback(&arguments, &ctx).await })
    }

    /// Answer the task as a person would, and wait for the call to end.
    async fn answer(&self, call: tokio::task::JoinHandle<Result<Vec<ContentBlock>, ToolFailure>>) {
        let task_id = self.web.first_task_id().await;
        self.web.complete(
            &task_id,
            &json!({"user_input": "done", "selected_options": [], "images": []}),
            false,
        );
        let content = tokio::time::timeout(Duration::from_secs(5), call)
            .await
            .expect("the call ends")
            .expect("join")
            .expect("content");
        assert!(matches!(content.as_slice(), [ContentBlock::Text(_)]));
    }

    /// The exit path after a call: nothing is left open and the lease goes back once.
    async fn leave(&self) {
        self.service.shutdown().await;
        assert!(self.service.inflight().is_empty());
        assert!(self.web.closed().is_empty());
        assert_eq!(self.provider.released.load(Ordering::SeqCst), 1);
    }
}

/// The task that reached the Web UI holds the prompt as the agent wrote it and no image.
fn assert_sent_as_written(rig: &Rig) {
    let posted = rig.web.posted();
    assert_eq!(posted.len(), 1);
    assert_eq!(posted[0]["prompt"], MESSAGE);
    assert!(posted[0].get("prompt_images").is_none(), "{}", posted[0]);
}

#[tokio::test]
async fn an_image_job_that_fails_sends_the_prompt_as_written_and_the_task_ends() {
    let rig = Rig::start(Job::Fail, fast()).await;
    let call = rig.start_call(Roots::Answer(Vec::new()), Cancel::never());
    rig.answer(call).await;
    assert_sent_as_written(&rig);
    rig.leave().await;
}

#[tokio::test]
async fn an_image_job_that_panics_is_a_failure_like_any_other() {
    let rig = Rig::start(Job::Panic, fast()).await;
    let call = rig.start_call(Roots::Answer(Vec::new()), Cancel::never());
    rig.answer(call).await;
    assert_sent_as_written(&rig);
    rig.leave().await;
}

#[tokio::test]
async fn an_image_job_that_runs_out_of_time_does_not_hold_the_call() {
    let rig = Rig::start(Job::Sleep(ms(1500)), fast()).await;
    let started = Instant::now();
    let call = rig.start_call(Roots::Answer(Vec::new()), Cancel::never());
    let task_id = rig.web.first_task_id().await;
    assert!(
        started.elapsed() < ms(1200),
        "the task waited for the job: {:?}",
        started.elapsed()
    );
    rig.web.complete(
        &task_id,
        &json!({"user_input": "done", "selected_options": [], "images": []}),
        false,
    );
    tokio::time::timeout(Duration::from_secs(5), call)
        .await
        .expect("the call ends")
        .expect("join")
        .expect("content");
    assert_sent_as_written(&rig);
    rig.leave().await;
}

#[tokio::test]
async fn a_client_that_never_answers_roots_list_does_not_hold_the_call() {
    let rig = Rig::start(Job::ReadOne, fast()).await;
    let started = Instant::now();
    let call = rig.start_call(Roots::Never, Cancel::never());
    rig.answer(call).await;
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
    // The job ran, and it ran with no roots from the client.
    assert_eq!(*lock(&rig.images.roots_seen), [Vec::<PathBuf>::new()]);
    rig.leave().await;
}

#[tokio::test]
async fn the_roots_of_the_client_reach_the_job() {
    let rig = Rig::start(Job::ReadOne, fast()).await;
    let roots = vec![PathBuf::from("/work"), PathBuf::from("/other")];
    let call = rig.start_call(Roots::Answer(roots.clone()), Cancel::never());
    rig.answer(call).await;
    assert_eq!(*lock(&rig.images.roots_seen), [roots]);
    rig.leave().await;
}

#[tokio::test]
async fn an_image_that_was_read_travels_with_the_task() {
    let rig = Rig::start(Job::ReadOne, fast()).await;
    let call = rig.start_call(Roots::Answer(Vec::new()), Cancel::never());
    rig.answer(call).await;
    let posted = rig.web.posted();
    assert_eq!(posted.len(), 1);
    let task_id = posted[0]["task_id"].as_str().expect("task_id");
    assert_eq!(
        posted[0]["prompt"],
        format!("look at ![shot](/api/tasks/{task_id}/images/0) please")
    );
    assert_eq!(
        posted[0]["prompt_images"],
        json!([{"data": "iVBORw0KGgo=", "mime_type": "image/png"}])
    );
    // `prompt_images` comes last, after the fields that every task has.
    let keys: Vec<&str> = posted[0]
        .as_object()
        .expect("object")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(keys.last(), Some(&"prompt_images"));
    rig.leave().await;
}

#[tokio::test]
async fn a_call_cancelled_during_the_image_job_leaves_nothing_open() {
    let rig = Rig::start(Job::Sleep(ms(600)), fast_but_patient()).await;
    let (handle, cancel) = Cancel::new();
    let call = rig.start_call(Roots::Answer(Vec::new()), cancel);
    tokio::time::sleep(ms(100)).await;
    handle.cancel();
    let outcome = tokio::time::timeout(Duration::from_secs(5), call)
        .await
        .expect("the call ends")
        .expect("join");
    assert_eq!(outcome.expect_err("cancelled"), ToolFailure::Cancelled);
    // No task was made, so there is nothing to close.
    assert!(rig.web.posted().is_empty());
    rig.leave().await;
}

/// A deadline for the image job that is longer than the test waits, so that only the cancel can
/// end the call.
fn fast_but_patient() -> Timings {
    Timings {
        local_images: Duration::from_secs(30),
        ..fast()
    }
}
