//! What a call does when the work on local images goes wrong: the prompt goes out as written, the
//! task still runs and ends, and the exit path still gives the lease of the Web UI back.
//!
//! Python wraps the whole step in `_prepare_local_images`, which never raises. A failure, a panic
//! in the worker and a deadline all end in the same place: the message as the agent wrote it.
//! The roots of the client have a deadline of their own, and a client that never answers does not
//! hold the call. The timings are shortened here, and the defaults are 3 s and 20 s.
//!
//! The same file shows what the call leaves alone: a prompt with no image link asks the client
//! nothing and reads nothing, a setting with no folder does the same, and the notifier is told the
//! prompt as the agent wrote it. A task that carries images is given more time to be posted, and
//! a task whose images were all refused is not.

mod fake_web_ui;
mod tasks_gap_support;

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::mcp::feedback::{
    CallContext, CallPeer, Cancel, FeedbackParts, FeedbackService, NoPeer, Timings, ToolFailure,
};
use ai_intervention_agent::mcp::local_images::{
    ImageFailure, LocalImages, PreparedPrompt, Reason, SkippedImage,
};
use ai_intervention_agent::mcp::notifier::{NewTask, NewTaskNotifier};
use ai_intervention_agent::mcp::response::ContentBlock;
use ai_intervention_agent::mcp::settings::RESUBMIT_PROMPT_DEFAULT;
use ai_intervention_agent::mcp::web_client::{Target, WebClient};
use ai_intervention_agent::mcp::webui::{AttachOnly, EnvLookup, WebUiError, WebUiProvider};
use fake_web_ui::MockWebUi;
use futures_util::future::BoxFuture;
use serde_json::{Map, Value, json};
use tasks_gap_support::{capture_logs, lines_about};
use tracing::Level;

const MESSAGE: &str = "look at ![shot](/work/a.png) please";

/// What the prompt holds in place of the image of `MESSAGE` when it was refused, in the words
/// that Python writes.
const REFUSED_NOTE: &str = "🖼️ *(image not shown: outside the allowed folders) `/work/a.png`*";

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
        post: Duration::from_secs(5),
        post_with_images: Duration::from_secs(15),
    }
}

/// What the image job of the double does.
enum Job {
    Fail,
    /// Fails with the text that Python logs for `RuntimeError("scanner exploded")`.
    Crash,
    Panic,
    /// Blocks for this long, then returns the prompt as it was.
    Sleep(Duration),
    /// Reads one image: the path in the prompt becomes a link to the task, and one image goes
    /// with the task.
    ReadOne,
    /// Refuses the one image: the path becomes a note in the prompt, and no image goes with the
    /// task.
    Refuse,
}

struct Images {
    job: Job,
    /// What `has_candidates` answers.
    candidates: bool,
    /// What `has_directories` answers.
    directories: bool,
    roots_seen: Mutex<Vec<Vec<PathBuf>>>,
    settings_seen: Mutex<Vec<Value>>,
}

impl Images {
    fn new(job: Job) -> Self {
        Self {
            job,
            candidates: true,
            directories: true,
            roots_seen: Mutex::new(Vec::new()),
            settings_seen: Mutex::new(Vec::new()),
        }
    }

    /// A prompt in which nothing looks like a link to a local image.
    fn without_candidates(mut self) -> Self {
        self.candidates = false;
        self
    }

    /// A setting that names no folder.
    fn without_directories(mut self) -> Self {
        self.directories = false;
        self
    }

    /// How often the job was started.
    fn jobs_started(&self) -> usize {
        lock(&self.roots_seen).len()
    }
}

impl LocalImages for Images {
    fn has_candidates(&self, _message: &str) -> bool {
        self.candidates
    }

    fn has_directories(&self, _setting: &Value) -> bool {
        self.directories
    }

    fn prepare(
        &self,
        setting: &Value,
        client_roots: &[PathBuf],
        message: &str,
        task_id: &str,
    ) -> Result<PreparedPrompt, ImageFailure> {
        lock(&self.roots_seen).push(client_roots.to_vec());
        lock(&self.settings_seen).push(setting.clone());
        match &self.job {
            Job::Fail => Err(ImageFailure("OSError: disk gone".to_owned())),
            Job::Crash => Err(ImageFailure("RuntimeError: scanner exploded".to_owned())),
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
            Job::Refuse => Ok(PreparedPrompt {
                prompt: message.replace("![shot](/work/a.png)", REFUSED_NOTE),
                images: Vec::new(),
                skipped: vec![SkippedImage {
                    reference: "/work/a.png".to_owned(),
                    reason: Reason::Outside,
                }],
            }),
        }
    }
}

/// How the client answers `roots/list`.
enum Roots {
    Answer(Vec<PathBuf>),
    Never,
    /// The call has no connection to ask. Python calls the tool with `ctx=None` for this.
    NoConnection,
}

struct Peer {
    roots: Roots,
    /// How often the client was asked for its roots.
    asked: Arc<AtomicUsize>,
}

impl CallPeer for Peer {
    fn log_info(&self, _message: &str, _extra: Map<String, Value>) {}

    fn progress(&self, _progress: f64, _message: &str) {}

    fn client_roots(&self) -> BoxFuture<'_, Vec<PathBuf>> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        match &self.roots {
            Roots::Answer(list) => {
                let list = list.clone();
                Box::pin(async move { list })
            }
            Roots::Never => Box::pin(std::future::pending()),
            Roots::NoConnection => Box::pin(async { Vec::new() }),
        }
    }
}

/// Remembers what the notifier is told about a new task.
#[derive(Default)]
struct Notes {
    told: Mutex<Vec<String>>,
}

impl NewTaskNotifier for Notes {
    fn new_task(&self, task: &NewTask<'_>) {
        lock(&self.told).push(task.message.to_owned());
    }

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
    notes: Arc<Notes>,
    roots_asked: Arc<AtomicUsize>,
}

impl Rig {
    async fn start(job: Job, timings: Timings) -> Self {
        Self::build(Images::new(job), timings, |_| {}).await
    }

    /// A rig with its own image double, and a change to the configuration before it is used.
    async fn build(images: Images, timings: Timings, tweak: impl FnOnce(&mut Config)) -> Self {
        let web = MockWebUi::start().await;
        let mut config = Config::default();
        config.web_ui.port = i64::from(web.port);
        config.web_ui.http_max_retries = 0;
        config.network_security.bind_interface = "127.0.0.1".to_owned();
        tweak(&mut config);
        let config = Arc::new(ConfigHandle::new(config));
        let env: EnvLookup = Arc::new(|_| None);
        let http = WebClient::new().expect("client");
        let provider = Arc::new(Leasing {
            inner: AttachOnly::new(config.clone(), env.clone(), http.clone()).expect("provider"),
            released: AtomicUsize::new(0),
        });
        let images = Arc::new(images);
        let notes = Arc::new(Notes::default());
        let service = FeedbackService::new(FeedbackParts {
            provider: provider.clone(),
            http,
            config,
            env,
            notifier: notes.clone(),
            images: images.clone(),
            timings,
        });
        Self {
            web,
            service,
            provider,
            images,
            notes,
            roots_asked: Arc::new(AtomicUsize::new(0)),
        }
    }

    fn start_call(
        &self,
        roots: Roots,
        cancel: Cancel,
    ) -> tokio::task::JoinHandle<Result<Vec<ContentBlock>, ToolFailure>> {
        self.start_call_with(MESSAGE, roots, cancel)
    }

    fn start_call_with(
        &self,
        message: &str,
        roots: Roots,
        cancel: Cancel,
    ) -> tokio::task::JoinHandle<Result<Vec<ContentBlock>, ToolFailure>> {
        let service = Arc::clone(&self.service);
        let peer: Arc<dyn CallPeer> = match roots {
            Roots::NoConnection => Arc::new(NoPeer),
            roots => Arc::new(Peer {
                roots,
                asked: Arc::clone(&self.roots_asked),
            }),
        };
        let ctx = CallContext { peer, cancel };
        let arguments = json!({ "message": message })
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
async fn a_call_with_no_connection_has_no_roots_and_still_reads_the_images_of_the_setting() {
    assert!(NoPeer.client_roots().await.is_empty());

    let rig = Rig::start(Job::ReadOne, fast()).await;
    let call = rig.start_call(Roots::NoConnection, Cancel::never());
    rig.answer(call).await;

    assert_eq!(*lock(&rig.images.roots_seen), [Vec::<PathBuf>::new()]);
    assert_eq!(rig.roots_asked.load(Ordering::SeqCst), 0);
    let posted = rig.web.posted();
    let task_id = posted[0]["task_id"].as_str().expect("task_id");
    assert_eq!(
        posted[0]["prompt"],
        format!("look at ![shot](/api/tasks/{task_id}/images/0) please")
    );
    assert_eq!(posted[0]["prompt_images"].as_array().map(Vec::len), Some(1));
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

/// The call left everything about images alone: the client was not asked, the job did not start,
/// and the task holds the prompt as written.
fn assert_left_alone(rig: &Rig, message: &str) {
    assert_eq!(
        rig.roots_asked.load(Ordering::SeqCst),
        0,
        "the client was asked for its roots"
    );
    assert_eq!(rig.images.jobs_started(), 0, "the image job started");
    let posted = rig.web.posted();
    assert_eq!(posted.len(), 1);
    assert_eq!(posted[0]["prompt"], message);
    assert!(posted[0].get("prompt_images").is_none(), "{}", posted[0]);
}

#[tokio::test]
async fn a_prompt_without_images_asks_nothing_and_reads_nothing() {
    let message = "plain text with [a link](https://example.com) and `code`";
    let images = Images::new(Job::ReadOne).without_candidates();
    let rig = Rig::build(images, fast(), |_| {}).await;
    let roots = Roots::Answer(vec![PathBuf::from("/work")]);
    let call = rig.start_call_with(message, roots, Cancel::never());
    rig.answer(call).await;
    assert_left_alone(&rig, message);
    rig.leave().await;
}

#[tokio::test]
async fn a_setting_that_names_no_folder_asks_nothing_and_reads_nothing() {
    let images = Images::new(Job::ReadOne).without_directories();
    let rig = Rig::build(images, fast(), |_| {}).await;
    let roots = Roots::Answer(vec![PathBuf::from("/work")]);
    let call = rig.start_call(roots, Cancel::never());
    rig.answer(call).await;
    assert_left_alone(&rig, MESSAGE);
    rig.leave().await;
}

#[tokio::test]
async fn the_setting_of_the_configuration_reaches_the_job() {
    let rig = Rig::start(Job::ReadOne, fast()).await;
    let call = rig.start_call(Roots::Answer(Vec::new()), Cancel::never());
    rig.answer(call).await;
    assert_eq!(*lock(&rig.images.settings_seen), [json!(["auto"])]);
    rig.leave().await;

    let rig = Rig::build(Images::new(Job::ReadOne), fast(), |config| {
        config.feedback.local_image_dirs = vec!["/work".to_owned(), "auto".to_owned()];
    })
    .await;
    let call = rig.start_call(Roots::Answer(Vec::new()), Cancel::never());
    rig.answer(call).await;
    assert_eq!(*lock(&rig.images.settings_seen), [json!(["/work", "auto"])]);
    rig.leave().await;
}

#[tokio::test]
async fn the_notifier_is_told_the_prompt_as_the_author_wrote_it() {
    let rig = Rig::start(Job::ReadOne, fast()).await;
    let call = rig.start_call(Roots::Answer(Vec::new()), Cancel::never());
    rig.answer(call).await;
    assert_eq!(*lock(&rig.notes.told), [MESSAGE]);
    // The task itself holds the rewritten prompt, and a push must not show a link to the Web UI.
    let posted = rig.web.posted();
    let prompt = posted[0]["prompt"].as_str().expect("prompt");
    assert!(prompt.contains("/api/tasks/"), "{prompt}");
    rig.leave().await;
}

/// Two limits for the request that creates a task, far apart, for a Web UI that is slow to answer.
fn slow_post() -> Timings {
    Timings {
        post: ms(300),
        post_with_images: Duration::from_secs(5),
        ..fast()
    }
}

#[tokio::test]
async fn a_task_with_images_is_given_longer_to_be_posted() {
    let rig = Rig::start(Job::ReadOne, slow_post()).await;
    rig.web.delay_post_reply(ms(900));
    let call = rig.start_call(Roots::Answer(Vec::new()), Cancel::never());
    let task_id = rig.web.first_task_id().await;
    // The Web UI knows the task only after it has answered the request.
    tokio::time::sleep(ms(1300)).await;
    rig.web.complete(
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
    assert_eq!(rig.web.posted().len(), 1);
    rig.leave().await;
}

#[tokio::test]
async fn a_task_without_images_is_given_the_short_time_to_be_posted() {
    let rig = Rig::start(Job::Sleep(Duration::ZERO), slow_post()).await;
    rig.web.delay_post_reply(ms(1500));
    let started = Instant::now();
    let call = rig.start_call(Roots::Answer(Vec::new()), Cancel::never());
    let content = tokio::time::timeout(Duration::from_secs(5), call)
        .await
        .expect("the call ends")
        .expect("join")
        .expect("content");
    assert!(
        started.elapsed() < ms(1200),
        "the call waited for the answer: {:?}",
        started.elapsed()
    );
    let [ContentBlock::Text(text)] = content.as_slice() else {
        panic!("one text block, got {content:?}");
    };
    // A task that cannot be posted ends the call with the sentence that asks the agent to retry.
    assert_eq!(text, RESUBMIT_PROMPT_DEFAULT);
    assert_eq!(rig.web.posted().len(), 1);
}

/// `test_a_prompt_whose_images_were_all_refused_sends_no_images_and_the_short_timeout`. The note
/// in the prompt shows on the wire, and so does the lack of an image, but a task made with an
/// empty `prompt_images` looks the same to the Web UI as one made without the key. The post time
/// shows only here: a Web UI that answers late ends the call at the short limit.
#[tokio::test]
async fn a_prompt_whose_images_were_all_refused_sends_no_images_and_the_short_timeout() {
    let rig = Rig::start(Job::Refuse, slow_post()).await;
    rig.web.delay_post_reply(ms(1500));
    let started = Instant::now();
    let call = rig.start_call(Roots::Answer(Vec::new()), Cancel::never());
    let content = tokio::time::timeout(Duration::from_secs(5), call)
        .await
        .expect("the call ends")
        .expect("join")
        .expect("content");
    assert!(
        started.elapsed() < ms(1200),
        "the call waited for the answer: {:?}",
        started.elapsed()
    );
    let [ContentBlock::Text(text)] = content.as_slice() else {
        panic!("one text block, got {content:?}");
    };
    assert_eq!(text, RESUBMIT_PROMPT_DEFAULT);

    let posted = rig.web.posted();
    assert_eq!(posted.len(), 1);
    assert!(posted[0].get("prompt_images").is_none(), "{}", posted[0]);
    assert_eq!(
        posted[0]["prompt"],
        format!("look at {REFUSED_NOTE} please")
    );
    assert!(
        posted[0]["prompt"]
            .as_str()
            .is_some_and(|prompt| prompt.contains("image not shown"))
    );
}

/// `test_a_crash_in_the_scanner_leaves_the_prompt_untouched_and_is_logged`. The image step logs
/// one warning, in the words of Python: the sentence, the name of the error and its text.
#[tokio::test]
async fn a_crash_in_the_scanner_leaves_the_prompt_untouched_and_is_logged() {
    capture_logs();
    let rig = Rig::start(Job::Crash, fast()).await;
    let call = rig.start_call(Roots::Answer(Vec::new()), Cancel::never());
    rig.answer(call).await;
    assert_sent_as_written(&rig);

    let lines = lines_about("scanner exploded");
    assert_eq!(lines.len(), 1, "{lines:?}");
    let (level, text) = &lines[0];
    assert_eq!(*level, Level::WARN);
    assert_eq!(
        text,
        "本地图片处理失败，提示词按原文发送: RuntimeError: scanner exploded"
    );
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
